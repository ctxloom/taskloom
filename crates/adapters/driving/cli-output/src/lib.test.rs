use cli_support::Exit;
use coded_diagnostic::Report;
use serde_json::{json, Value};

use super::*;

const DEMO: presentation::Source = (
    "demo",
    "demo-previewed = nothing was changed; run { $apply_command }\n\
     demo-broke = it broke\n\
     demo-heads-up = mind { $what }\n",
);

fn catalog() -> Catalog {
    Catalog::en_us(&[cli_support::EN_US, DEMO]).expect("the catalog loads")
}

struct Shape(Vec<u32>);

impl Render for Shape {
    fn json(&self) -> impl Serialize + '_ {
        &self.0
    }

    fn text(&self, out: &mut dyn Write) -> io::Result<()> {
        writeln!(out, "shape {}", self.0.len())
    }
}

impl View for Shape {
    const TYPE: &'static str = "demo.cli.v1.Shape";
}

fn said(output: &Output<'_>, view: &Shape) -> String {
    let mut out = Vec::new();
    output.answer(&mut out, view).expect("written");
    String::from_utf8(out).expect("utf-8")
}

fn document(text: &str) -> Value {
    serde_json::from_str(text).expect("one JSON document")
}

fn heads_up() -> Report {
    Report::new("demo-heads-up").arg("what", "the step")
}

#[test]
fn test_an_answer_under_json_is_the_envelope_with_its_value_and_no_notes() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    let doc = document(&said(&output, &Shape(vec![1, 2])));
    assert_eq!(doc["tidemark"], json!(1));
    assert_eq!(doc["source"], json!("demo"));
    assert_eq!(doc["type"], json!("demo.cli.v1.Shape"));
    assert_eq!(doc["value"], json!([1, 2]));
    assert_eq!(doc["notes"], json!([]));
    assert_eq!(doc["error"], Value::Null);
}

#[test]
fn test_an_empty_list_is_an_empty_array_in_the_value() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    assert_eq!(
        document(&said(&output, &Shape(Vec::new())))["value"],
        json!([])
    );
}

#[test]
fn test_an_answer_under_text_is_the_views_text_alone() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Text, &catalog);
    assert_eq!(said(&output, &Shape(vec![1])), "shape 1\n");
}

#[test]
fn test_a_notice_under_json_is_a_note_of_the_answer_and_nothing_on_the_error_stream() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    let mut err = Vec::new();
    output.notice(&heads_up(), &mut err).expect("said");
    assert!(err.is_empty(), "nothing on stderr under json");
    let doc = document(&said(&output, &Shape(vec![])));
    let notes = doc["notes"].as_array().expect("notes");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["code"], json!("demo-heads-up"));
    assert_eq!(notes[0]["message"], json!("mind the step"));
    assert_eq!(notes[0]["severity_text"], json!("WARN"));
}

#[test]
fn test_a_notice_under_text_is_a_line_on_the_error_stream() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Text, &catalog);
    let mut err = Vec::new();
    output.notice(&heads_up(), &mut err).expect("said");
    assert_eq!(String::from_utf8(err).unwrap(), "demo: mind the step\n");
}

#[test]
fn test_a_preview_is_an_info_note_coded_previewed_with_the_apply_command() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    output
        .previewed("demo go --yes", &mut Vec::new())
        .expect("said");
    let doc = document(&said(&output, &Shape(vec![7])));
    assert_eq!(doc["value"], json!([7]));
    let note = &doc["notes"][0];
    assert_eq!(note["code"], json!("demo-previewed"));
    assert_eq!(note["severity_text"], json!("INFO"));
    assert_eq!(note["ext"]["args"]["apply_command"], json!("demo go --yes"));
}

#[test]
fn test_a_failure_under_json_has_no_value_and_holds_its_line_as_the_error() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    output.notice(&heads_up(), &mut err).expect("said");
    let failure = Failure::new(Report::new("demo-broke"), Exit::FAILED);
    output.failed(&failure, &mut out, &mut err).expect("said");
    assert!(err.is_empty(), "nothing on stderr under json");
    let doc = document(&String::from_utf8(out).unwrap());
    assert_eq!(doc["value"], Value::Null);
    assert_eq!(doc["type"], Value::Null);
    assert_eq!(doc["error"]["code"], json!("demo-broke"));
    assert_eq!(doc["error"]["message"], json!("it broke"));
    assert_eq!(doc["notes"][0]["code"], json!("demo-heads-up"));
}

#[test]
fn test_a_failure_under_text_is_a_line_on_the_error_stream_and_nothing_on_stdout() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Text, &catalog);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let failure = Failure::new(Report::new("demo-broke"), Exit::FAILED);
    output.failed(&failure, &mut out, &mut err).expect("said");
    assert!(out.is_empty());
    assert_eq!(String::from_utf8(err).unwrap(), "demo: it broke\n");
}

#[test]
fn test_a_stream_is_one_compact_line_an_answer_and_ends_with_the_failure() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog).stream();
    let mut out = Vec::new();
    output.answer(&mut out, &Shape(vec![1])).expect("written");
    output.answer(&mut out, &Shape(vec![2])).expect("written");
    let failure = Failure::new(Report::new("demo-broke"), Exit::FAILED);
    output
        .failed(&failure, &mut out, &mut Vec::new())
        .expect("said");
    let text = String::from_utf8(out).unwrap();
    let lines: Vec<Value> = text.lines().map(document).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["value"], json!([1]));
    assert_eq!(lines[1]["value"], json!([2]));
    assert_eq!(lines[2]["value"], Value::Null);
    assert_eq!(lines[2]["error"]["code"], json!("demo-broke"));
}

#[test]
fn test_a_diagnostic_as_a_line_carries_its_code_and_args() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    let line = output.line(&heads_up());
    assert_eq!(line.code, "demo-heads-up");
    assert_eq!(line.message, "mind the step");
}

#[test]
fn test_an_answer_that_is_a_failure_under_json_is_one_document_with_value_and_error() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Json, &catalog);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let failure = Failure::new(Report::new("demo-broke"), Exit::FAILED);
    output
        .answer_failed(&mut out, &Shape(vec![3]), &failure, &mut err)
        .expect("said");
    assert!(err.is_empty());
    let doc = document(&String::from_utf8(out).unwrap());
    assert_eq!(doc["value"], json!([3]));
    assert_eq!(doc["type"], json!("demo.cli.v1.Shape"));
    assert_eq!(doc["error"]["code"], json!("demo-broke"));
}

#[test]
fn test_an_answer_that_is_a_failure_under_text_is_the_answer_then_the_line_on_err() {
    let catalog = catalog();
    let output = Output::new("demo", Format::Text, &catalog);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let failure = Failure::new(Report::new("demo-broke"), Exit::FAILED);
    output
        .answer_failed(&mut out, &Shape(vec![3]), &failure, &mut err)
        .expect("said");
    assert_eq!(String::from_utf8(out).unwrap(), "shape 1\n");
    assert_eq!(String::from_utf8(err).unwrap(), "demo: it broke\n");
}
