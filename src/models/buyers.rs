pub use super::_entities::buyers::{ActiveModel, Entity, Model};
use sea_orm::entity::prelude::*;
pub type Buyers = Entity;

// created_at/updated_at sao geridos pelo DEFAULT CURRENT_TIMESTAMP do
// SQLite (tabela raw-SQL, mesmo padrao de harvesters) - sem hook manual.
impl ActiveModelBehavior for ActiveModel {}

// implement your read-oriented logic here
impl Model {}

// implement your write-oriented logic here
impl ActiveModel {}

// implement your custom finders, selectors oriented logic here
impl Entity {}
