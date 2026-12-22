use super::{error::not_built, *};

pub(super) fn routes(app: &Arc<App>) -> Router {
    Router::new()
        .route("/removal", put(not_built).post(not_built).delete(not_built))
        .with_state(app.clone())
}
