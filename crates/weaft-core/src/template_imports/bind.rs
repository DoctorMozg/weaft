//! Render-time binding of declared imports as bare names (ADR-0043).
//!
//! Each module is imported inside its own `{% with %}` frame and handed to `_weaft_import`,
//! which checks its exports and parks it in a render temp; `_weaft_bind` then reads names back.

use crate::ir::TemplateImport;
use minijinja::value::{Value, ValueKind};
use minijinja::{Environment, Error, ErrorKind, State};
use std::fmt::Write as _;
use std::sync::Arc;

/// The one-line template that binds every declared name; empty when nothing is declared.
pub(crate) fn prelude(imports: &[TemplateImport]) -> String {
    let mut text = String::new();
    for (index, entry) in imports.iter().enumerate() {
        let _ = write!(
            text,
            "{{%- with -%}}{{%- import \"{}\" as _weaft_module -%}}\
             {{{{- _weaft_import({index}, _weaft_module) -}}}}{{%- endwith -%}}",
            entry.from
        );
    }
    for (index, entry) in imports.iter().enumerate() {
        for name in &entry.names {
            let _ = write!(
                text,
                "{{%- set {name} = _weaft_bind({index}, \"{name}\") -%}}"
            );
        }
    }
    text
}

/// Install `_weaft_import` and `_weaft_bind` for the prelude built from the same `imports`.
pub(crate) fn register(env: &mut Environment<'static>, imports: &[TemplateImport]) {
    let entries: Arc<[TemplateImport]> = imports.into();
    env.add_function(
        "_weaft_import",
        move |state: &State, index: usize, module: Value| -> Result<String, Error> {
            let entry = entries
                .get(index)
                .ok_or_else(|| invalid(index, "no such entry"))?;
            for name in &entry.names {
                let value = module.get_attr(name)?;
                if value.is_undefined() {
                    let message = format!("`{name}` is not exported by `{}`", entry.from);
                    return Err(invalid(index, &message));
                }
                if !is_callable(&value) {
                    let message = format!("`{name}` from `{}` is not callable", entry.from);
                    return Err(invalid(index, &message));
                }
            }
            state.set_temp(&temp_key(index), module);
            Ok(String::new())
        },
    );
    env.add_function(
        "_weaft_bind",
        |state: &State, index: usize, name: String| -> Result<Value, Error> {
            state
                .get_temp(&temp_key(index))
                .ok_or_else(|| invalid(index, "not imported"))?
                .get_attr(&name)
        },
    );
}

fn temp_key(index: usize) -> String {
    format!("weaft.template_imports.{index}")
}

fn invalid(index: usize, message: &str) -> Error {
    Error::new(
        ErrorKind::InvalidOperation,
        format!("template_imports[{index}]: {message}"),
    )
}

/// Macros and native functions, decided without calling the value.
fn is_callable(value: &Value) -> bool {
    match value.kind() {
        // In MiniJinja 2.24 only boxed functions report `Plain`.
        ValueKind::Plain => true,
        ValueKind::Map => {
            let Some(object) = value.as_object() else {
                return false;
            };
            // Debug of the object, not the `Value`: a module's `Value` Debug renders its text.
            match value.get_attr("name").ok().as_ref().and_then(Value::as_str) {
                Some(name) if !name.is_empty() => {
                    format!("{object:?}") == format!("<macro {name}>")
                },
                _ => false,
            }
        },
        _ => false,
    }
}

#[cfg(test)]
#[path = "bind_tests.rs"]
mod tests;
