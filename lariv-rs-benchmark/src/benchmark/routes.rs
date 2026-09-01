use frunk::hlist::HList;

use lariv_rs::http::{HttpCapability, MountRoutes, Route, RouteRegistrar};
use lariv_rs::tag::Tagged;

use super::handlers;

pub struct ArticlesListRouteTag;
pub struct ArticlesCreateRouteTag;
pub struct ArticlesDetailRouteTag;
pub struct ArticlesUpdateRouteTag;
pub struct ArticlesDeleteRouteTag;
pub struct TruncateRouteTag;
pub struct CounterRouteTag;
pub struct TaskSubmitRouteTag;
pub struct TaskStatusRouteTag;
pub struct WebsocketRouteTag;

#[derive(Clone, Copy, Default)]
pub struct Hook;

#[allow(
    clippy::type_complexity,
    reason = "HList of this plugin's routes plus prior plugins' R"
)]
impl<R> RouteRegistrar<HttpCapability<R>> for Hook
where
    R: HList + MountRoutes + Clone,
{
    type Output = HttpCapability<
        frunk::HList![
            Tagged<ArticlesListRouteTag, Route>,
            Tagged<ArticlesCreateRouteTag, Route>,
            Tagged<ArticlesDetailRouteTag, Route>,
            Tagged<ArticlesUpdateRouteTag, Route>,
            Tagged<ArticlesDeleteRouteTag, Route>,
            Tagged<TruncateRouteTag, Route>,
            Tagged<CounterRouteTag, Route>,
            Tagged<TaskSubmitRouteTag, Route>,
            Tagged<TaskStatusRouteTag, Route>,
            Tagged<WebsocketRouteTag, Route>,
            ...R
        ],
    >;

    fn register_routes(self, http: HttpCapability<R>) -> Self::Output {
        http.prepend::<WebsocketRouteTag>(Route::get("/api/ws", handlers::websocket::ws_handler))
            .prepend::<TaskStatusRouteTag>(Route::get(
                "/api/task/{id}",
                handlers::task::task_status,
            ))
            .prepend::<TaskSubmitRouteTag>(Route::post("/api/task", handlers::task::submit_task))
            .prepend::<CounterRouteTag>(Route::post(
                "/api/counter",
                handlers::counter::increment_counter,
            ))
            .prepend::<TruncateRouteTag>(Route::post(
                "/api/truncate",
                handlers::truncate::truncate_articles,
            ))
            .prepend::<ArticlesDeleteRouteTag>(Route::delete(
                "/api/articles/{id}",
                handlers::articles::delete_article,
            ))
            .prepend::<ArticlesUpdateRouteTag>(Route::put(
                "/api/articles/{id}",
                handlers::articles::update_article,
            ))
            .prepend::<ArticlesDetailRouteTag>(Route::get(
                "/api/articles/{id}",
                handlers::articles::get_article,
            ))
            .prepend::<ArticlesCreateRouteTag>(Route::post(
                "/api/articles",
                handlers::articles::create_article,
            ))
            .prepend::<ArticlesListRouteTag>(Route::get(
                "/api/articles",
                handlers::articles::list_articles,
            ))
    }
}
