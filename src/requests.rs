use laravel::container::Inject;
use laravel::prelude::*;

use crate::entry::{Entry, Summary};
use crate::store::Store;

pub async fn index(store: Inject<Store>) -> Json<Vec<Summary>> {
    Json(store.summaries())
}

pub async fn show(store: Inject<Store>, Params(id): Params<String>) -> laravel::Result<Json<Entry>> {
    let Some(entry) = store.find(&id) else {
        laravel::abort!(404);
    };

    Ok(Json(entry))
}
