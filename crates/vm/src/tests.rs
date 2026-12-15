use super::{Value, Vm};
use glui_bytecode::*;

mod bits_and_scalars;
mod calls_and_budgets;
mod collections;
mod fuzz;
mod retained;
#[path = "../../test_seed.rs"]
mod test_seed;
mod verify_and_package;

fn function(name: &str, arity: u16, registers: u16, code: Vec<Op>) -> Function {
    Function {
        name: name.into(),
        arity,
        registers,
        code,
        locations: vec![],
    }
}

fn program(init: Function) -> Program {
    Program {
        functions: vec![init, function("update", 2, 2, vec![Op::Return(0)])],
        init: 0,
        update: 1,
        slots: vec![],
        effects: false,
        subscriptions: None,
        model_schema: String::new(),
    }
}

fn diagnostic(program: Program) -> String {
    format!(
        "{:#}",
        Vm::new(program)
            .err()
            .expect("malformed bytecode should be rejected")
    )
}
