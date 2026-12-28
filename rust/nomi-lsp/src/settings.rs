//! What the user sets in the editor.

use serde_json::Value;

/// Which inlay hints the editor wants. A client sends them when it starts and
/// again when one changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hints {
    /// The name of the parameter that a positional argument fills.
    pub parameter_names: bool,
    /// The type of a binding that is written without one.
    pub binding_types: bool,
    /// The type after each stage of a pipe over several lines.
    pub pipe_types: bool,
}

impl Default for Hints {
    fn default() -> Hints {
        Hints {
            parameter_names: true,
            binding_types: true,
            pipe_types: true,
        }
    }
}

impl Hints {
    /// Takes what `sent` sets, `{"inlayHints": {…}}` or the same under
    /// `nomi`, which wins. What it leaves out stays as it is.
    pub fn apply(&mut self, sent: &Value) {
        let hints = [&sent["nomi"]["inlayHints"], &sent["inlayHints"]];
        let Some(hints) = hints.into_iter().find(|x| x.is_object()) else {
            return;
        };
        for (name, field) in [
            ("parameterNames", &mut self.parameter_names),
            ("bindingTypes", &mut self.binding_types),
            ("pipeTypes", &mut self.pipe_types),
        ] {
            *field = hints[name].as_bool().unwrap_or(*field);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_a_client_leaves_out_stays() {
        let mut hints = Hints::default();
        hints.apply(&json!({"inlayHints": {"bindingTypes": false}}));
        hints.apply(&json!({
            "inlayHints": {"parameterNames": false},
            "nomi": {"inlayHints": {"pipeTypes": false}},
        }));
        hints.apply(&json!(["inlayHints"]));
        let set = Hints {
            parameter_names: true,
            binding_types: false,
            pipe_types: false,
        };
        assert_eq!(hints, set);
    }
}
