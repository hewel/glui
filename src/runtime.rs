use anyhow::{Context, Result, anyhow, bail, ensure};
use ibex_seam::{HostRoot, RunOutcome};
use ibex_value::Value;
use ibex_vm::{Vm, VmConfig, VmError, object::get_prop_result};
#[cfg(any(test, feature = "gui-bench"))]
use serde_json::json;

use crate::protocol::{self, Id, Op};
use crate::{
    Event,
    compile::compile,
    events::{DISPOSE, EventShapes, KINDS, MOUNT},
};

#[derive(Clone, Copy)]
pub(super) enum Script<'a> {
    Source(&'a str),
    Bytecode(&'a [u8]),
    #[cfg(feature = "gui-bench")]
    Program(&'a candidates::Program),
}

#[derive(Clone, Copy)]
pub(crate) enum Request<'a> {
    Mount,
    Event(Id, &'a Event),
    Decide(Id, &'a Event),
    Dispose,
}

impl Request<'_> {
    fn kind(self) -> usize {
        match self {
            Self::Mount => MOUNT,
            Self::Event(_, event) | Self::Decide(_, event) => event.kind(),
            Self::Dispose => DISPOSE,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        KINDS[self.kind()]
    }

    #[cfg(any(test, feature = "gui-bench"))]
    fn encode(self) -> String {
        let kind = self.name();
        match self {
            Self::Mount | Self::Dispose => json!({"type": kind}),
            Self::Event(id, Event::Click) => json!({"type": kind, "id": id}),
            Self::Event(id, event) | Self::Decide(id, event) => json!({
                "type": kind, "id": id, "value": event.with_payload(|p| p.json()),
                "synchronous": matches!(self, Self::Decide(..)),
            }),
        }
        .to_string()
    }
}

pub(crate) struct Runtime {
    pub(crate) vm: Vm,
    dispatcher: HostRoot,
    kinds: Vec<HostRoot>,
    shapes: EventShapes,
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
    #[cfg(all(test, feature = "gui-bench"))]
    fn new(source: &str, fuel: u64) -> Result<Self> {
        Self::initialize(Script::Source(source), fuel, |_| Ok(()))
    }

    pub(super) fn initialize(
        script: Script<'_>,
        fuel: u64,
        mut sample: impl FnMut(&'static str) -> Result<()>,
    ) -> Result<Self> {
        // Ibex takes ownership of the module bytes for the lifetime of this realm.
        let code = match script {
            Script::Source(source) => compile(source, "app.js")
                .map_err(|_| anyhow!("compiling application script failed"))?,
            Script::Bytecode(code) => code.to_vec(),
            #[cfg(feature = "gui-bench")]
            Script::Program(program) => program.code().to_vec(),
        };
        sample(if matches!(script, Script::Source(_)) {
            "compile"
        } else {
            "bytecode"
        })?;
        let mut vm = Vm::new(VmConfig::default()).map_err(failure)?;
        ibex_web_core::install(&mut vm).context("installing Ibex Web Core")?;
        sample("ibex")?;
        vm.set_fuel_budget(30_000_000);
        #[cfg(feature = "gui-bench")]
        if let Script::Program(program) = script {
            program.install_payload(&mut vm)?;
        }
        vm.run_module(code)
            .map_err(failure)
            .context("loading application script")?;
        #[cfg(feature = "gui-bench")]
        if let Script::Program(program) = script {
            program.finish_load(&mut vm)?;
        }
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
        sample("script")?;
        Ok(Self {
            vm,
            dispatcher,
            kinds,
            shapes: EventShapes::default(),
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
        if let Request::Event(id, event) | Request::Decide(id, event) = request {
            args[1] = Value::from_f64(id.into());
            args[2] = self.shapes.value(&mut self.vm, event)?;
            if matches!(request, Request::Decide(..)) {
                args[3] = Value::from_bool(true);
            }
        }
        args[0] = self
            .vm
            .read_host_root(&self.kinds[request.kind()])
            .context("event kind expired")?;
        Ok(args)
    }

    pub(super) fn dispatch<T>(
        &mut self,
        #[cfg(feature = "gui-bench")] transport: &mut candidates::Transport,
        request: Request<'_>,
        consume: impl FnOnce(Vec<Op<'_>>) -> Result<T>,
    ) -> Result<T> {
        #[cfg(feature = "gui-bench")]
        let frame;
        #[cfg(feature = "gui-bench")]
        let ops = if let Some(frames) = &mut transport.frames {
            frame = frames.call(self, request, false).context("frame")?;
            frame.decode().context("decode frame")?
        } else {
            transport.array_turn(self, request)?
        };
        #[cfg(not(feature = "gui-bench"))]
        let ops = self.turn(request)?;
        consume(ops)
    }

    pub(crate) fn turn(&mut self, request: Request<'_>) -> Result<Vec<Op<'_>>> {
        let args = self.arguments(request)?;
        let result = self.call(&args).context("dispatch")?;
        // Ops may borrow VM strings. The exclusive turn borrow prevents JS or GC until replay ends.
        protocol::decode(&self.vm, result).context("decode")
    }

    #[cfg(any(test, feature = "gui-bench"))]
    fn json_argument(&mut self, request: Request<'_>) -> Result<Value> {
        self.vm
            .alloc_str(&request.encode())
            .map(Value::from_string)
            .map_err(|_| anyhow!("allocating JSON request failed"))
    }
}

#[cfg(feature = "gui-bench")]
pub(crate) mod candidates;
#[cfg(test)]
mod comparison;
#[cfg(feature = "gui-bench")]
mod frame;
#[cfg(all(test, feature = "gui-bench"))]
mod profile;
