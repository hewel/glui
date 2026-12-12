use anyhow::{Context, Result, anyhow, bail};
use ibex_compile::{CompileOptions, compile_source};
use ibex_seam::{HostRoot, RunOutcome, as_str_cow};
use ibex_value::Value;
use ibex_vm::{Vm, VmConfig, object::get_prop_result};
use serde_json::Value as Json;

pub struct Runtime {
    vm: Vm,
    dispatcher: HostRoot,
}

impl Runtime {
    pub fn new(source: &str) -> Result<Self> {
        let code = compile_source(
            source,
            &CompileOptions {
                filename: "build/app.js".into(),
                is_typescript: false,
                ..Default::default()
            },
        )
        .map_err(|err| anyhow!("compiling app to Ibex bytecode: {err}"))?;
        let mut vm = Vm::new(VmConfig::default())?;
        ibex_web_core::install(&mut vm).context("installing Ibex Web Core")?;
        vm.set_fuel_budget(30_000_000);
        vm.run_module(code).context("initializing the app bundle")?;
        let name = vm.roots.atoms.intern("prototypeTurn");
        let global = Value::from_object(vm.roots.intrinsics.global_obj);
        let entry = get_prop_result(&mut vm, global, name, None)
            .map_err(|e| anyhow!("looking up prototypeTurn: {}", vm.format_value(e)))?;
        anyhow::ensure!(entry.is_object(), "bundle did not register prototypeTurn");
        let dispatcher = vm.pin_host_root(entry, 0);
        Ok(Self { vm, dispatcher })
    }

    pub fn turn(&mut self, request: Json) -> Result<Vec<Json>> {
        let input = self
            .vm
            .alloc_str(&request.to_string())
            .map_err(|_| anyhow!("Ibex string allocation failed"))?;
        let dispatcher = self
            .vm
            .read_host_root(&self.dispatcher)
            .context("dispatcher root expired")?;
        // Synchronous prototype: fail the turn rather than publish a partial mutation batch.
        self.vm.set_fuel_budget(5_000_000);
        let outcome = self
            .vm
            .call_value_stepped(dispatcher, Value::UNDEFINED, &[Value::from_string(input)])
            .with_context(|| format!("Effect UI turn {request}"))?;
        let RunOutcome::Completed(result) = outcome else {
            bail!("Effect UI turn {request} exceeded its fuel budget")
        };
        let encoded = as_str_cow(&self.vm, result)
            .context("prototypeTurn did not return a mutation batch string")?;
        serde_json::from_str(&encoded).context("decoding Effect UI mutations")
    }
}
