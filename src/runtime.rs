use anyhow::{Context, Result, anyhow, bail, ensure};
use ibex_compile::{CompileOptions, compile_source};
use ibex_seam::{HostRoot, RunOutcome};
use ibex_value::Value;
use ibex_vm::{Vm, VmConfig, VmError, object::get_prop_result};
#[cfg(test)]
use serde_json::json;

use crate::Event;
use crate::protocol::{self, Id, Op};

#[derive(Clone, Copy)]
pub(crate) enum Request<'a> {
    Mount,
    Event(Id, &'a Event),
    Dispose,
}

const KINDS: [&str; 5] = ["mount", "click", "input", "scroll", "dispose"];

impl Request<'_> {
    fn kind(self) -> usize {
        match self {
            Self::Mount => 0,
            Self::Event(_, Event::Click) => 1,
            Self::Event(_, Event::Input(_)) => 2,
            Self::Event(_, Event::Scroll { .. }) => 3,
            Self::Dispose => 4,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        KINDS[self.kind()]
    }

    #[cfg(test)]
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
    kinds: Vec<HostRoot>,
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
        let name = vm.roots.atoms.intern("blitzTurn");
        let global = Value::from_object(vm.roots.intrinsics.global_obj);
        let entry = get_prop_result(&mut vm, global, name, None)
            .map_err(|_| anyhow!("looking up turn dispatcher failed"))?;
        ensure!(entry.is_object(), "missing turn dispatcher");
        let dispatcher = vm.pin_host_root(entry, 0);
        let kinds = KINDS
            .into_iter()
            .map(|name| {
                let string = vm
                    .alloc_str(name)
                    .map_err(|_| anyhow!("allocating event name failed"))?;
                Ok(vm.pin_host_root(Value::from_string(string), 0))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            vm,
            dispatcher,
            kinds,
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

    fn arguments(&mut self, request: Request<'_>) -> Result<[Value; 4]> {
        let mut args = [Value::UNDEFINED; 4];
        args[1] = Value::from_i32(0);
        if let Request::Event(id, event) = request {
            args[1] = Value::from_f64(id.into());
            match event {
                Event::Click => {}
                Event::Input(text) => {
                    let string = self
                        .vm
                        .alloc_str(text)
                        .map_err(|_| anyhow!("allocating input failed"))?;
                    args[2] = Value::from_string(string);
                }
                Event::Scroll { top, height } => {
                    args[2] = Value::from_f64(*top);
                    args[3] = Value::from_i32(*height);
                }
            }
        }
        args[0] = self
            .vm
            .read_host_root(&self.kinds[request.kind()])
            .context("event kind expired")?;
        Ok(args)
    }

    pub(crate) fn turn(&mut self, request: Request<'_>) -> Result<Vec<Op<'_>>> {
        let args = self.arguments(request)?;
        let result = self.call(&args).context("dispatch")?;
        // Ops may borrow VM strings. The exclusive turn borrow prevents JS or GC until replay ends.
        protocol::decode(&self.vm, result).context("decode")
    }

    #[cfg(test)]
    fn json_argument(&mut self, request: Request<'_>) -> Result<Value> {
        self.vm
            .alloc_str(&request.encode())
            .map(Value::from_string)
            .map_err(|_| anyhow!("allocating JSON request failed"))
    }
}

#[cfg(test)]
mod comparison;
#[cfg(all(test, feature = "gui-bench"))]
mod profile;
