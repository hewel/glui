use anyhow::{Context, Result, anyhow, bail, ensure};
use ibex_compile::{CompileOptions, compile_source};
use ibex_seam::{HostRoot, RunOutcome, as_str_cow};
use ibex_value::Value;
use ibex_vm::{Vm, VmConfig, VmError, object::get_prop_result};
use serde_json::json;

use crate::Event;
use crate::protocol::{self, Id, Op};

#[derive(Clone, Copy)]
pub(crate) enum Request<'a> {
    Mount,
    Event(Id, &'a Event),
    Dispose,
}

impl Request<'_> {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Mount => "mount",
            Self::Event(_, Event::Click) => "click",
            Self::Event(_, Event::Input(_)) => "input",
            Self::Event(_, Event::Scroll { .. }) => "scroll",
            Self::Dispose => "dispose",
        }
    }

    fn encode(self) -> String {
        let kind = self.name();
        match self {
            Self::Mount | Self::Dispose => json!({"type": kind}),
            Self::Event(id, Event::Click) => json!({"type": kind, "id": id}),
            Self::Event(id, Event::Input(text)) => json!({"type": kind, "id": id, "value": text}),
            Self::Event(id, Event::Scroll { top, height }) => {
                json!({"type": kind, "id": id, "value": { "top": top, "height": height }})
            }
        }
        .to_string()
    }
}

pub(crate) struct Runtime {
    pub(crate) vm: Vm,
    dispatcher: HostRoot,
    fuel: u64,
}

// VmError::Thrown contains guest-controlled exception text, possibly user input.
fn failure(error: VmError) -> anyhow::Error {
    match error {
        VmError::Thrown(_) => anyhow!("JavaScript exception"),
        VmError::BudgetExceeded => anyhow!("fuel exhausted"),
        VmError::OutOfMemory => anyhow!("VM out of memory"),
        VmError::Verify(_) => anyhow!("bytecode verification failed"),
        VmError::Internal(_) => anyhow!("VM internal error"),
    }
}

impl Runtime {
    pub(crate) fn new(source: &str, fuel: u64) -> Result<Self> {
        let code = compile_source(
            source,
            &CompileOptions {
                filename: "app.js".into(),
                is_typescript: false,
                ..Default::default()
            },
        )
        .map_err(|_| anyhow!("compiling application script failed"))?;
        let mut vm = Vm::new(VmConfig::default()).map_err(failure)?;
        ibex_web_core::install(&mut vm).context("installing Ibex Web Core")?;
        vm.set_fuel_budget(30_000_000);
        vm.run_module(code)
            .map_err(failure)
            .context("loading application script")?;
        let name = vm.roots.atoms.intern("prototypeTurn");
        let global = Value::from_object(vm.roots.intrinsics.global_obj);
        let entry = get_prop_result(&mut vm, global, name, None)
            .map_err(|_| anyhow!("looking up turn dispatcher failed"))?;
        ensure!(entry.is_object(), "missing turn dispatcher");
        let dispatcher = vm.pin_host_root(entry, 0);
        Ok(Self {
            vm,
            dispatcher,
            fuel,
        })
    }

    fn call(&mut self, args: &[Value]) -> Result<Value> {
        // Load the root after any argument allocations, which can move it during GC.
        let dispatcher = self
            .vm
            .read_host_root(&self.dispatcher)
            .context("dispatcher root expired")?;
        self.vm.set_fuel_budget(self.fuel);
        match self
            .vm
            .call_value_stepped(dispatcher, Value::UNDEFINED, args)
            .map_err(failure)?
        {
            RunOutcome::Completed(value) => Ok(value),
            RunOutcome::OutOfFuel => bail!("fuel exhausted"),
        }
    }

    pub(crate) fn turn(&mut self, request: Request<'_>) -> Result<Vec<Op<'_>>> {
        let encoded = self
            .vm
            .alloc_str(&request.encode())
            .map_err(|_| anyhow!("allocating request failed"))?;
        let result = self
            .call(&[Value::from_string(encoded)])
            .context("dispatch")?;
        let encoded = as_str_cow(&self.vm, result).context("expected JSON mutation batch")?;
        protocol::decode_json(&encoded).context("decode")
    }
}
