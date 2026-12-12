//! Only the opt-in comparison host knows about alternate transports. One choice per VM.
mod artifact;

use super::{Request, Runtime, failure, frame::Frames};
use crate::{
    App, Script,
    protocol::{self, Op, direct, schema},
};
use anyhow::{Context, Result, bail, ensure};
use ibex_seam::as_str_cow;
use ibex_value::Value;
use ibex_vm::Vm;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Codec {
    Json,
    Direct,
    Numeric,
    Frame,
    Plain,
    Compact,
}

#[derive(Clone, Copy)]
pub(super) struct Bundle {
    codec: Codec,
    pub(super) code: &'static [u8],
    #[cfg(test)]
    pub(super) name: &'static str,
    #[cfg(test)]
    pub(super) source_bytes: usize,
    css: &'static str,
    classes: &'static [&'static str],
    digest: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/artifacts.rs"));

impl Bundle {
    fn verify(&self) -> Result<()> {
        ensure!(
            format!(
                "{:x}",
                Sha256::digest(include_bytes!("../../protocol.json"))
            ) == schema::DIGEST,
            "stale protocol bindings"
        );
        ensure!(
            artifact::digest(
                schema::VERSION,
                schema::DIGEST,
                &format!("{:?}", self.codec),
                self.code,
                self.css,
                self.classes,
            ) == self.digest,
            "incompatible protocol, script, stylesheet or class manifest"
        );
        if matches!(self.codec, Codec::Numeric | Codec::Frame) {
            std::sync::LazyLock::force(&schema::TAGS);
            std::sync::LazyLock::force(&schema::ATTRIBUTES);
        }
        Ok(())
    }
}

/// A verified, complete benchmark bundle. Selection and validation precede VM creation.
pub struct Program {
    bundle: Bundle,
    codec: Codec,
    payload: Option<String>,
    timed: bool,
    micro: bool,
}

impl Program {
    pub(super) fn prepare(
        bundle: Bundle,
        payload: Option<&serde_json::Value>,
        json: bool,
        timed: bool,
        micro: bool,
    ) -> Result<Self> {
        bundle.verify()?;
        ensure!(
            !json || bundle.codec == Codec::Direct,
            "JSON requires direct tuples"
        );
        let codec = if json { Codec::Json } else { bundle.codec };
        Ok(Self {
            bundle,
            codec,
            payload: payload.map(ToString::to_string),
            timed,
            micro,
        })
    }

    pub(super) fn code(&self) -> &'static [u8] {
        self.bundle.code
    }

    pub(super) fn install_payload(&self, vm: &mut Vm) -> Result<()> {
        if let Some(json) = &self.payload {
            let data = vm
                .alloc_str(json)
                .map_err(|_| anyhow::anyhow!("allocating application data failed"))?;
            vm.set_global("blitzPayload", Value::from_string(data))
                .map_err(failure)?;
        }
        Ok(())
    }

    pub(super) fn finish_load(&self, vm: &mut Vm) -> Result<()> {
        if self.payload.is_some() {
            ensure!(
                vm.delete_global("blitzPayload"),
                "releasing application data failed"
            );
        }
        let wrapper: &[u8] = if self.timed {
            vm.set_global("blitzJson", Value::from_bool(self.codec == Codec::Json))
                .map_err(failure)?;
            vm.set_global("blitzMicro", Value::from_bool(self.micro))
                .map_err(failure)?;
            include_bytes!(concat!(env!("OUT_DIR"), "/timed.ibc"))
        } else if self.codec == Codec::Json {
            include_bytes!(concat!(env!("OUT_DIR"), "/json.ibc"))
        } else {
            return Ok(());
        };
        vm.run_module(wrapper.to_vec())
            .map_err(failure)
            .context("loading benchmark wrapper")?;
        Ok(())
    }

    pub fn dashboard(codec: &str, payload: &serde_json::Value) -> Result<Self> {
        let bundle = match codec {
            "json" | "direct" => DASHBOARD,
            "numeric" => DASHBOARD_NUMERIC,
            "frame" => DASHBOARD_FRAME,
            _ => bail!("expected json, direct, numeric or frame"),
        };
        Self::prepare(bundle, Some(payload), codec == "json", false, false)
    }

    /// Select the native renderer independently from the transport experiment.
    #[cfg(feature = "frontends")]
    pub fn frontend(name: &str, payload: &serde_json::Value) -> Result<Self> {
        let bundle = match name {
            "effect" => DASHBOARD,
            "lui" => DASHBOARD_LUI,
            "solid" => DASHBOARD_SOLID,
            "react" => DASHBOARD_REACT,
            _ => bail!("expected effect, lui, solid or react"),
        };
        Self::prepare(bundle, Some(payload), false, false, false)
    }

    pub fn disclosure(compact: bool) -> Result<Self> {
        Self::prepare(
            if compact {
                DISCLOSURE_COMPACT
            } else {
                DISCLOSURE
            },
            None,
            false,
            false,
            false,
        )
    }

    pub fn app(&self) -> App<'_> {
        let mut app = App::with_script(Script::Program(self));
        app.css = self.bundle.css;
        app
    }
}

pub(crate) struct Transport {
    pub(super) codec: Codec,
    pub(crate) frames: Option<Frames>,
    pub(super) classes: &'static [&'static str],
}

impl Transport {
    pub(crate) fn new(app: &App<'_>) -> Result<Self> {
        let mut codec = Codec::Direct;
        let mut classes = &[][..];
        if let Script::Program(program) = app.script {
            if matches!(program.codec, Codec::Plain | Codec::Compact) {
                ensure!(
                    app.css == program.bundle.css,
                    "stylesheet changed after verification"
                );
            }
            codec = program.codec;
            classes = program.bundle.classes;
        }
        Ok(Self {
            codec,
            classes,
            frames: (codec == Codec::Frame).then(Frames::default),
        })
    }

    pub(super) fn decode<'a>(&self, vm: &'a Vm, result: Value) -> Result<Vec<Op<'a>>> {
        match self.codec {
            Codec::Direct => protocol::decode(vm, result),
            Codec::Numeric => direct::decode_numeric(vm, result),
            Codec::Plain | Codec::Compact => direct::decode_styles(vm, result, self.classes),
            Codec::Json | Codec::Frame => unreachable!("separate payload type"),
        }
    }

    pub(crate) fn array_turn<'a>(
        &self,
        runtime: &'a mut Runtime,
        request: Request<'_>,
    ) -> Result<Vec<Op<'a>>> {
        if self.codec == Codec::Direct {
            return runtime.turn(request);
        }
        if self.codec == Codec::Json {
            let arg = runtime.json_argument(request)?;
            let result = runtime.call(&[arg]).context("dispatch")?;
            let encoded = as_str_cow(&runtime.vm, result).context("expected JSON batch")?;
            return protocol::decode_json(&encoded).context("decode");
        }
        let args = runtime.arguments(request)?;
        let result = runtime.call(&args).context("dispatch")?;
        self.decode(&runtime.vm, result).context("decode")
    }
}

#[cfg(test)]
mod tests;
