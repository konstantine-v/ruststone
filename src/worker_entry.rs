//! Cloudflare Workers glue: the fetch handler and the outbound HTTP client.

use std::{sync::OnceLock, time::Duration};

use axum::{body::Body, http::Response, Router};
use futures_util::{
    future::{select, Either},
    pin_mut,
};
use tower::ServiceExt;
use url::Url;
use worker::{
    event, send::SendFuture, AbortController, Context, Delay, Env, Fetch, Headers, HttpRequest,
    Request, RequestInit,
};

use crate::{
    app,
    auth::Auth,
    lodestone::{BoxFuture, Fetcher, Lodestone, LodestoneError, Reply, Selectors},
    settings::Settings,
};

/// Built once per isolate, so selectors compile once and the cache survives
/// between requests. It must not hold request-bound I/O objects.
static ROUTER: OnceLock<Router> = OnceLock::new();

fn build(env: &Env) -> Result<Router, String> {
    let settings = Settings::from_vars(|name| env.var(name).ok().map(|v| v.to_string()))?;
    let lodestone = Lodestone::new(settings, Selectors::load()?, WorkerFetch)?;
    let token = env.secret("API_TOKEN").ok().map(|s| s.to_string());
    Ok(app::router(lodestone, Auth::new(token.as_deref())))
}

#[event(fetch)]
async fn fetch(req: HttpRequest, env: Env, _ctx: Context) -> worker::Result<Response<Body>> {
    let router = if let Some(router) = ROUTER.get() {
        router
    } else {
        let router = build(&env).map_err(worker::Error::RustError)?;
        ROUTER.get_or_init(|| router)
    };
    let Ok(response) = router.clone().oneshot(req.map(Body::new)).await;
    Ok(response)
}

struct WorkerFetch;

impl Fetcher for WorkerFetch {
    fn get<'a>(
        &'a self,
        url: &'a Url,
        user_agent: &'a str,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<Reply, LodestoneError>> {
        // JS futures are !Send, but Workers are single-threaded.
        Box::pin(SendFuture::new(get(url, user_agent, timeout)))
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'_, ()> {
        Box::pin(SendFuture::new(async move { Delay::from(duration).await }))
    }
}

async fn get(url: &Url, user_agent: &str, timeout: Duration) -> Result<Reply, LodestoneError> {
    let controller = AbortController::default();
    let signal = controller.signal();
    let reply = async {
        let headers = Headers::new();
        headers.set("user-agent", user_agent)?;
        let mut init = RequestInit::new();
        init.with_headers(headers);
        let request = Request::new_with_init(url.as_str(), &init)?;
        let mut response = Fetch::Request(request).send_with_signal(&signal).await?;
        Ok::<_, worker::Error>((response.status_code(), response.text().await?))
    };
    let delay = Delay::from(timeout);
    pin_mut!(reply, delay);

    match select(reply, delay).await {
        Either::Left((Ok((status, body)), _)) => Ok(Reply { status, body }),
        Either::Left((Err(err), _)) => Err(LodestoneError::Transport(err.to_string())),
        Either::Right(_) => {
            controller.abort();
            Err(LodestoneError::Timeout)
        }
    }
}
