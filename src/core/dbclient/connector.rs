use core::fmt;

use crate::core::proto;

#[derive(Debug)]
pub enum ConnectorError {
    InvalidRequest(&'static str),
    PostgresError(tokio_postgres::Error),
    RedisError(redis::RedisError),
}

impl fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectorError::InvalidRequest(s) => write!(f, "invalid request: {s}"),
            ConnectorError::PostgresError(e) => write!(f, "postgres error: {e}"),
            ConnectorError::RedisError(e) => write!(f, "redis error: {e}"),
        }
    }
}

pub type GetObjectsResult = proto::common::DbObject;
pub type GetObjectRequest = proto::common::DbObjectDescriptor;
pub type GetObjectResult = proto::common::DbObject;
pub type ListAllItemsFromObjectRequest = proto::common::DbObjectDescriptor;
pub type ListAllItemsFromObjectResult = proto::common::DbRecord;
pub type ExecuteRawQueryResult = proto::queries::ExecuteRawQueryResponse;

pub struct AddRecordToObjectRequest {
    pub descriptor: proto::common::DbObjectDescriptor,
    pub record: proto::common::DbRecord,
}

pub struct RemoveRecordFromObjectRequest {
    pub descriptor: proto::common::DbObjectDescriptor,
    pub record: proto::common::DbRecord,
}

pub struct UpdateRecordOfObjectRequest {
    pub descriptor: proto::common::DbObjectDescriptor,
    pub old_object: proto::common::DbRecord,
    pub new_object: proto::common::DbRecord,
}

pub struct ExecuteRawQueryRequest {
    pub query: String,
}

#[async_trait::async_trait]
pub trait Connector: Send {
    async fn get_objects(&mut self) -> Result<GetObjectsResult, ConnectorError>;
    async fn get_object(
        &mut self,
        req: GetObjectRequest,
    ) -> Result<GetObjectResult, ConnectorError>;
    async fn list_all_items_from_object(
        &mut self,
        req: ListAllItemsFromObjectRequest,
    ) -> Result<ListAllItemsFromObjectResult, ConnectorError>;

    async fn add_record_to_object(
        &mut self,
        req: AddRecordToObjectRequest,
    ) -> Result<(), ConnectorError>;

    async fn remove_record_from_object(
        &mut self,
        req: RemoveRecordFromObjectRequest,
    ) -> Result<(), ConnectorError>;

    async fn update_record_from_object(
        &mut self,
        req: UpdateRecordOfObjectRequest,
    ) -> Result<(), ConnectorError>;

    async fn execute_raw_query(
        &mut self,
        req: ExecuteRawQueryRequest,
    ) -> Result<ExecuteRawQueryResult, ConnectorError>;
}
