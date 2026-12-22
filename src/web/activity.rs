use super::{error::not_built, *};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/activity", get(not_built))
        .with_state(app.clone())
}
