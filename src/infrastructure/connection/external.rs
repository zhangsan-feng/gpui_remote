use crate::{domain::session::ProxyConfig, infrastructure::InfrastructureContext};

use super::{ConnectionFuture, ConnectionPort};

impl ConnectionPort for InfrastructureContext {
    fn connect<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        proxy: Option<&'a ProxyConfig>,
    ) -> ConnectionFuture<'a> {
        Box::pin(crate::infrastructure::proxy::connect((host, port), proxy))
    }
}
