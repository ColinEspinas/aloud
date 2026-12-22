//! What the agent said, as the conversation takes it.

use serde_json::Value;

/// One thing the agent said, as the conversation takes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A piece of text of the answer, as it is written, in the message
    /// named.
    Text { message: String, text: String },
    /// A whole block of text of the answer, once written.
    TextDone { message: String, text: String },
    /// The agent calls a tool.
    ToolCalled {
        id: String,
        name: String,
        input: Value,
    },
    /// A tool's call is known by another name: what it runs, once written.
    ToolNamed { id: String, name: String },
    /// A tool answered.
    ToolAnswered {
        id: String,
        failed: bool,
        text: String,
    },
    /// The turn ended.
    Ended {
        failed: bool,
        /// The answer's last text, or why it failed.
        text: String,
        cost_usd: Option<f64>,
    },
}
