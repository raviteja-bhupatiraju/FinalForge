//! A disposable database connection opened and released on its worker.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::designer::dbmodule::ConnectionSpec;
use crate::designer::sshtunnel::{self, TunnelSpec};
use ccl::app::App;
use ccl::db::engine::{self, JobLink, Params};

pub(super) struct Probe {
    spec: ConnectionSpec,
    tunnel: Option<TunnelSpec>,
    link: JobLink,
    params: Params,
}

impl Probe {
    /// The engine provider and location/credential settings belong to the UI thread.
    pub(super) fn prepare(
        app: &mut App,
        spec: ConnectionSpec,
        tunnel: Option<TunnelSpec>,
    ) -> Result<Self, String> {
        let component = spec.make(app)?;
        let params = ccl::db::transaction::connection(app, component)
            .ok_or_else(|| "the connection is gone".to_string())
            .and_then(|c| c.engine_params());
        app.destroy(component);
        let mut params = params?;
        let engine = spec.engine.engine();
        if engine == "odbc" {
            params.push(("timeout".into(), "15".into()));
        }
        Ok(Self {
            spec,
            tunnel,
            link: engine::job_link(engine)?,
            params,
        })
    }

    pub(super) fn test(mut self, dismissed: &AtomicBool) -> Result<(), String> {
        if dismissed.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some(file) = self.spec.missing_file() {
            return Err(format!("The database file {file} does not exist"));
        }
        if let Some(tunnel) = &self.tunnel {
            let port =
                sshtunnel::ensure_while(tunnel, || dismissed.load(Ordering::Acquire))?.to_string();
            for (k, v) in &mut self.params {
                match k.as_str() {
                    "host" => *v = "127.0.0.1".into(),
                    "port" => *v = port.clone(),
                    _ => {}
                }
            }
        }
        if dismissed.load(Ordering::Acquire) {
            return Ok(());
        }
        ccl::db::runner::probe(self.link, self.spec.engine.engine(), &self.params)
    }
}
