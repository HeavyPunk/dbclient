use crate::core::{
    dbclient::connector::{
        AddRecordToObjectRequest, Connector, ConnectorError, ExecuteRawQueryRequest,
        ExecuteRawQueryResult, GetObjectRequest, GetObjectResult, GetObjectsResult,
        ListAllItemsFromObjectRequest, ListAllItemsFromObjectResult, RemoveRecordFromObjectRequest,
        UpdateRecordOfObjectRequest,
    }, proto::{self, impls},
};

pub struct RedisConfig {
    pub uri: String,
}

pub struct RedisConnector {
    pub config: RedisConfig,
}

impl From<redis::RedisError> for super::super::connector::ConnectorError {
    fn from(value: redis::RedisError) -> Self {
        Self::RedisError(value)
    }
}

impl proto::redis::RedisValue {
    pub fn into_redis_type(&self) -> Option<&'static str> {
        match &self.value {
            Some(proto::redis::redis_value::Value::String(_)) => Some("string"),
            Some(proto::redis::redis_value::Value::Bytes(_)) => Some("bytes"),
            _ => None,
        }
    }
}

impl proto::redis::RedisRecord {
    fn from_redis_type(r#type: &String) -> Option<proto::redis::redis_record::Record> {
        match r#type.as_str() {
            "string" => Some(proto::redis::redis_record::Record::String(proto::redis::RedisRecordString{value: None})),
            "list" => Some(proto::redis::redis_record::Record::List(proto::redis::RedisRecordList{value: Vec::new()})),
            "set" => Some(proto::redis::redis_record::Record::Set(proto::redis::RedisRecordSet{value: Vec::new()})),
            "zset" => Some(proto::redis::redis_record::Record::Zset(proto::redis::RedisRecordZSet{value: Vec::new()})),
            "hash" => Some(proto::redis::redis_record::Record::Hash(proto::redis::RedisRecordHash{value: Vec::new()})),
            _ => None
        }
    }
}

fn parse_command(input: &str) -> Result<Vec<String>, ConnectorError> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut has_content = false;

    for ch in input.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            has_content = true;
            continue;
        }

        match (quote, ch) {
            (_, '\\') => escaped = true,
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => {
                current.push(c);
                has_content = true;
            }
            (None, '\'' | '"') => quote = Some(ch),
            (None, c) if c.is_whitespace() => {
                if has_content {
                    args.push(std::mem::take(&mut current));
                    has_content = false;
                }
            }
            (None, c) => {
                current.push(c);
                has_content = true;
            }
        }
    }

    if escaped || quote.is_some() {
        return Err(ConnectorError::InvalidRequest(
            "raw Redis query contains an unterminated quote or escape",
        ));
    }
    if has_content {
        args.push(current);
    }
    if args.is_empty() {
        return Err(ConnectorError::InvalidRequest("raw Redis query is empty"));
    }
    Ok(args)
}

fn redis_value(value: redis::Value) -> Option<proto::redis::RedisValue> {
    use proto::redis::{RedisValue, RedisValueBytes, RedisValueString, redis_value::Value};

    let value = match value {
        redis::Value::Nil => return Some(RedisValue { value: None }),
        redis::Value::BulkString(value) => {
            if let Ok(value) = String::from_utf8(value.clone()) {
                Value::String(RedisValueString { value: Some(value) })
            } else {
                Value::Bytes(RedisValueBytes { value: Some(value) })
            }
        }
        redis::Value::SimpleString(value) | redis::Value::VerbatimString { text: value, .. } => {
            Value::String(RedisValueString { value: Some(value) })
        }
        redis::Value::Int(value) => Value::String(RedisValueString {
            value: Some(value.to_string()),
        }),
        redis::Value::Double(value) => Value::String(RedisValueString {
            value: Some(value.to_string()),
        }),
        redis::Value::Boolean(value) => Value::String(RedisValueString {
            value: Some(value.to_string()),
        }),
        redis::Value::BigNumber(value) => Value::String(RedisValueString {
            value: Some(value.to_string()),
        }),
        _ => return None,
    };

    Some(RedisValue { value: Some(value) })
}

fn redis_record(value: redis::Value) -> proto::common::DbRecord {
    use proto::redis::{RedisRecord, RedisRecordList, RedisRecordSet, redis_record::Record};

    let record = match value {
        redis::Value::Array(values) => Record::List(RedisRecordList {
            value: values.into_iter().filter_map(redis_value).collect(),
        }),
        redis::Value::Set(values) => Record::Set(RedisRecordSet {
            value: values.into_iter().filter_map(redis_value).collect(),
        }),
        redis::Value::Map(values) => Record::List(RedisRecordList {
            value: values
                .into_iter()
                .flat_map(|(key, value)| [redis_value(key), redis_value(value)])
                .flatten()
                .collect(),
        }),
        value => Record::String(proto::redis::RedisRecordString {
            value: redis_value(value),
        }),
    };

    proto::common::DbRecord {
        specification: Some(proto::common::db_record::Specification::Redis(
            RedisRecord {
                record: Some(record),
            },
        )),
    }
}

#[async_trait::async_trait]
impl Connector for RedisConnector {
    async fn get_objects(&mut self) -> Result<GetObjectsResult, ConnectorError> {
        let client = redis::Client::open(self.config.uri.clone())?;
        let mut connection = client.get_multiplexed_async_connection().await?;
        let mut keys = Vec::new();
        let mut scan = redis::AsyncCommands::scan::<String>(&mut connection).await?;

        while let Some(key) = scan.next_item().await {
            keys.push(proto::redis::RedisObjectKey {
                descriptor: Some(proto::redis::RedisObjectKeyDescriptor { key }),
            });
        }

        Ok(proto::common::DbObject {
            specification: Some(proto::common::db_object::Specification::Redis(
                proto::redis::RedisObject { keys },
            )),
        })
    }

    async fn get_object(
        &mut self,
        req: GetObjectRequest,
    ) -> Result<GetObjectResult, ConnectorError> {
        let Some(proto::common::db_object_descriptor::Descriptor::Redis(descriptor)) =
            req.descriptor
        else {
            return Err(ConnectorError::InvalidRequest(
                "redis object key descriptor is required",
            ));
        };

        Ok(proto::common::DbObject {
            specification: Some(proto::common::db_object::Specification::Redis(
                proto::redis::RedisObject {
                    keys: vec![proto::redis::RedisObjectKey {
                        descriptor: Some(descriptor),
                    }],
                },
            )),
        })
    }

    async fn list_all_items_from_object(
        &mut self,
        req: ListAllItemsFromObjectRequest,
    ) -> Result<ListAllItemsFromObjectResult, ConnectorError> {
        let Some(proto::common::db_object_descriptor::Descriptor::Redis(proto::redis::RedisObjectKeyDescriptor{key})) = req.descriptor else {
            return Err(ConnectorError::InvalidRequest("required object key to do request"))
        };

        let client = redis::Client::open(self.config.uri.clone())?;
        let mut connection = client.get_multiplexed_async_connection().await?;
        let key_type: String = redis::AsyncCommands::key_type(&mut connection, &key).await?;
        let Some(rec) = proto::redis::RedisRecord::from_redis_type(&key_type) else {
            return Err(ConnectorError::InvalidRequest("unsupported type of key value"))
        };
        let record = match rec {
            proto::redis::redis_record::Record::String(_) => {
                let str: String = redis::AsyncCommands::get(&mut connection, &key).await?;
                proto::common::DbRecord {
                    specification: Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord {
                            record: Some(proto::redis::redis_record::Record::String(proto::redis::RedisRecordString {
                                value: Some(proto::redis::RedisValue {
                                    value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString {
                                        value: Some(str),
                                    }))
                                })
                            }))
                        })
                    )
                }
            },
            proto::redis::redis_record::Record::List(_) => {
                let list: Vec<String> = redis::AsyncCommands::lrange(&mut connection, &key, 0, -1).await?;
                let proto_list: Vec<_> = list.into_iter().map(|e| proto::redis::RedisValue {
                    value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString {
                        value: Some(e)
                    }))
                }).collect();

                proto::common::DbRecord {
                    specification: Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord {
                            record: Some(proto::redis::redis_record::Record::List(proto::redis::RedisRecordList {
                                value: proto_list
                            }))
                        }
                    ))
                }
            },
            proto::redis::redis_record::Record::Set(_) => {
                let set: Vec<String> = redis::AsyncCommands::smembers(&mut connection, &key).await?;
                let proto_set: Vec<_> = set.into_iter().map(|e| proto::redis::RedisValue {
                    value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString {
                        value: Some(e)
                    }))
                }).collect();

                proto::common::DbRecord {
                    specification: Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord {
                            record: Some(proto::redis::redis_record::Record::Set(proto::redis::RedisRecordSet {
                                value: proto_set
                            }))
                        }
                    ))
                }
            },
            proto::redis::redis_record::Record::Zset(_) => {
                let zset: Vec<String> = redis::AsyncCommands::zrange(&mut connection, &key, 0, -1).await?;
                let proto_zset: Vec<_> = zset.into_iter().map(|e| proto::redis::RedisValue {
                    value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString {
                        value: Some(e)
                    }))
                }).collect();

                proto::common::DbRecord {
                    specification: Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord {
                            record: Some(proto::redis::redis_record::Record::Zset(proto::redis::RedisRecordZSet {
                                value: proto_zset
                            }))
                        }
                    ))
                }
            },
            proto::redis::redis_record::Record::Hash(_) => {
                let hash: Vec<String> = redis::AsyncCommands::hgetall(&mut connection, &key).await?;
                let proto_hash: Vec<_> = hash.windows(2).into_iter().map(|e| proto::redis::RedisRecordHashPair {
                    key: Some(proto::redis::RedisValue {
                        value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString {
                            value: Some(e[0].clone())
                        }))
                    }),
                    value: Some(proto::redis::RedisValue {
                        value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString {
                            value: Some(e[1].clone())
                        }))
                    })
                }).collect();

                proto::common::DbRecord {
                    specification: Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord {
                            record: Some(proto::redis::redis_record::Record::Hash(proto::redis::RedisRecordHash {
                                value: proto_hash
                            }))
                        }
                    ))
                }
            },
            proto::redis::redis_record::Record::Json(_) => todo!(),
            proto::redis::redis_record::Record::Stream(_) => todo!(),
        };
        Ok(record)
    }

    async fn add_record_to_object(
        &mut self,
        req: AddRecordToObjectRequest,
    ) -> Result<(), ConnectorError> {
        todo!()
    }

    async fn remove_record_from_object(
        &mut self,
        req: RemoveRecordFromObjectRequest,
    ) -> Result<(), ConnectorError> {
        let Some(proto::common::db_object_descriptor::Descriptor::Redis(proto::redis::RedisObjectKeyDescriptor{key})) = req.descriptor.descriptor else {
            return Err(ConnectorError::InvalidRequest("required object key to do request"))
        };

        let client = redis::Client::open(self.config.uri.clone())?;
        let mut connection = client.get_multiplexed_async_connection().await?;
        let key_type: String = redis::AsyncCommands::key_type(&mut connection, &key).await?;
        let Some(record_type) = proto::redis::RedisRecord::from_redis_type(&key_type) else {
            return Err(ConnectorError::InvalidRequest("unsupported type of key value"))
        };

        macro_rules! assert_matching_record_type {
            ($type:path) => {
                let Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord { record: Some($type(_)) }
                        )) = req.record.specification else {
                    return Err(ConnectorError::InvalidRequest("record type should match key type"))
                };
            };
        }

        match record_type {
            proto::redis::redis_record::Record::String(_) => {
                let Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord { record: Some(proto::redis::redis_record::Record::String(_)) }
                        )) = req.record.specification else {
                    return Err(ConnectorError::InvalidRequest("record type should match key type"))
                };
                let _: String = redis::AsyncCommands::del(&mut connection, &key).await?;
            },
            proto::redis::redis_record::Record::List(_) => todo!(),
            proto::redis::redis_record::Record::Set(_) => {
                let Some(proto::common::db_record::Specification::Redis(
                        proto::redis::RedisRecord {
                            record: Some(proto::redis::redis_record::Record::Set(proto::redis::RedisRecordSet {
                                value: set_values
                            }))
                    })) = req.record.specification else {
                    return Err(ConnectorError::InvalidRequest("record type should match key type"))
                };

                let members: Vec<_> = set_values.iter().filter_map(|val| {
                    // TODO: implement value -> string
                    val.value.as_ref().map(|v| match v {
                        proto::redis::redis_value::Value::String(redis_str) =>
                            redis_str.value.clone().unwrap_or(String::default()),
                        proto::redis::redis_value::Value::Bytes(redis_bytes) => {
                            let default = vec![];
                            let bytes = redis_bytes.value.as_ref().unwrap_or(&default);
                            impls::bytes_to_hex(&bytes)
                        },
                    })
                }).collect();

                let _: String = redis::AsyncCommands::srem(&mut connection, &key, members).await?;
            },
            proto::redis::redis_record::Record::Zset(_) => todo!(),
            proto::redis::redis_record::Record::Hash(_) => todo!(),
            proto::redis::redis_record::Record::Json(_) => todo!(),
            proto::redis::redis_record::Record::Stream(_) => todo!(),
        };
        Ok(())
    }

    async fn update_record_from_object(
        &mut self,
        req: UpdateRecordOfObjectRequest,
    ) -> Result<(), ConnectorError> {
        let Some(proto::common::db_object_descriptor::Descriptor::Redis(proto::redis::RedisObjectKeyDescriptor{key})) = req.descriptor.descriptor else {
            return Err(ConnectorError::InvalidRequest("required object key to do request"))
        };

        let Some(
            proto::common::db_record::Specification::Redis(
                proto::redis::RedisRecord {
                    record: Some(
                        proto::redis::redis_record::Record::String(
                            proto::redis::RedisRecordString {
                                value: Some(proto::redis::RedisValue {
                                    value: Some(proto::redis::redis_value::Value::String(proto::redis::RedisValueString{
                                        value: Some(new_str)}
                                    ))
                                })
                            }
                        )
                    )}
        )) = req.new_object.specification else {
            return Err(ConnectorError::InvalidRequest("new value for record is required"))
        };


        let client = redis::Client::open(self.config.uri.clone())?;
        let mut connection = client.get_multiplexed_async_connection().await?;
        let key_type: String = redis::AsyncCommands::key_type(&mut connection, &key).await?;
        let Some(rec) = proto::redis::RedisRecord::from_redis_type(&key_type) else {
            return Err(ConnectorError::InvalidRequest("unsupported type of key value"))
        };

        match rec {
            proto::redis::redis_record::Record::String(_) => {
                let _status: String = redis::AsyncCommands::set(&mut connection, &key, new_str).await?;
                Ok(())
            },
            proto::redis::redis_record::Record::List(redis_record_list) => todo!(),
            proto::redis::redis_record::Record::Set(redis_record_set) => todo!(),
            proto::redis::redis_record::Record::Zset(redis_record_zset) => todo!(),
            proto::redis::redis_record::Record::Hash(redis_record_hash) => todo!(),
            proto::redis::redis_record::Record::Json(redis_record_json) => todo!(),
            proto::redis::redis_record::Record::Stream(redis_record_stream) => todo!(),
        }
    }

    async fn execute_raw_query(
        &mut self,
        req: ExecuteRawQueryRequest,
    ) -> Result<ExecuteRawQueryResult, ConnectorError> {
        let args = parse_command(&req.query)?;
        let client = redis::Client::open(self.config.uri.clone())?;
        let mut connection = client.get_multiplexed_async_connection().await?;

        let mut command = redis::cmd(&args[0]);
        for arg in &args[1..] {
            command.arg(arg);
        }
        let response: redis::Value = command.query_async(&mut connection).await?;

        let result = match response {
            redis::Value::Okay => proto::queries::query_result::Result::Status("OK".to_owned()),
            redis::Value::SimpleString(status) => {
                proto::queries::query_result::Result::Status(status)
            }
            response => proto::queries::query_result::Result::Record(redis_record(response)),
        };

        Ok(proto::queries::ExecuteRawQueryResponse {
            result: Some(proto::queries::QueryResult {
                result: Some(result),
            }),
        })
    }
}
