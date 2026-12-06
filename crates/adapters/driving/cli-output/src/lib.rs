//! What a frontend prints through, so none writes the envelope itself: an
//! [`Output`] holds the voice of rust-support's `cli-support`, and says an
//! answer ([`Output::answer`]), a notice ([`Output::notice`], a preview's
//! [`Output::previewed`]) and a failure ([`Output::failed`]).
//!
//! Under text the streams are as a person has always read them: the answer
//! on standard output, a notice or a failure on the error stream after the
//! program's name. Under a structured format everything goes to standard
//! output as the family's envelope: the answer is its `value`, the notices
//! its `notes` and a failure its `error`, with no value.

use std::io::{self, Write};

use cli_support::{Failure, Said, Voice};
use coded_diagnostic::{Diagnostic, Report, Severity};
use presentation::line::Line;
use presentation::{Catalog, Format, Render, Typed};
use serde::{Serialize, Serializer};

/// A [`Render`]ed answer that names its schema: the envelope's `type`.
pub trait View: Render {
    /// The value's schema name, versioned (`taskloom.cli.v1.Task`).
    const TYPE: &'static str;
}

/// A view's JSON as the envelope's value.
struct Doc<'a, V>(&'a V);

impl<V: View> Typed for Doc<'_, V> {
    const TYPE: &'static str = V::TYPE;
}

impl<V: View> Serialize for Doc<'_, V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.json().serialize(serializer)
    }
}

/// The suffix of the code of a preview's note: `<program>-previewed`.
const PREVIEWED: &str = "previewed";

/// Says a command's answer, notices and failure in a format.
pub struct Output<'c> {
    voice: Voice<'c>,
    prog: &'static str,
    format: Format,
    catalog: &'c Catalog,
}

impl<'c> Output<'c> {
    /// An output for `prog`'s command, saying in `format` from `catalog`.
    pub fn new(prog: &'static str, format: Format, catalog: &'c Catalog) -> Output<'c> {
        Output {
            voice: Voice::new(prog, format, catalog),
            prog,
            format,
            catalog,
        }
    }

    /// This output as a stream: each answer is one compact line.
    pub fn stream(self) -> Output<'c> {
        Output {
            voice: self.voice.stream(),
            ..self
        }
    }

    /// The format it says in.
    pub fn format(&self) -> Format {
        self.format
    }

    /// The catalog it says from.
    pub fn catalog(&self) -> &'c Catalog {
        self.catalog
    }

    /// `view`, the command's answer: its text under text, the envelope
    /// (the notices said since the last answer among its notes) otherwise.
    pub fn answer<V: View>(&self, out: &mut dyn Write, view: &V) -> io::Result<()> {
        self.voice.answer(out, &Doc(view), |out| view.text(out))
    }

    /// A notice: under text on `err`, after the program's name; otherwise
    /// held as a note of the next answer.
    pub fn notice(&self, notice: &dyn Diagnostic, err: &mut dyn Write) -> io::Result<()> {
        match self.format {
            Format::Text => writeln!(err, "{}: {}", self.prog, self.catalog.message(notice)),
            _ => self.voice.say(Said::Notice(notice), err),
        }
    }

    /// The note of a preview, said before its answer: nothing was changed,
    /// and `apply_command` makes the change. Its code is
    /// `<program>-previewed`, which the program's own catalog words.
    pub fn previewed(&self, apply_command: &str, err: &mut dyn Write) -> io::Result<()> {
        let note = Report::new(format!("{}-{PREVIEWED}", self.prog))
            .with_severity(Severity::Info)
            .arg("apply_command", apply_command);
        self.notice(&note, err)
    }

    /// The command's failure: under text on `err`, after the program's
    /// name; otherwise the document that carries it as its `error`, with
    /// the notices held. A stream ends with it.
    pub fn failed(
        &self,
        failure: &Failure,
        out: &mut dyn Write,
        err: &mut dyn Write,
    ) -> io::Result<()> {
        match self.format {
            Format::Text => writeln!(
                err,
                "{}: {}",
                self.prog,
                self.catalog.message(&*failure.cause)
            ),
            _ => {
                self.voice.say(Said::Failure(failure), err)?;
                self.voice.close(out)
            }
        }
    }

    /// An answer that is also a failure (a check that found problems):
    /// `view`, and `failure` with it. Under text the answer on `out` and the
    /// failure on `err`, after the program's name, as ever; otherwise one
    /// document carrying the value and the error both.
    pub fn answer_failed<V: View>(
        &self,
        out: &mut dyn Write,
        view: &V,
        failure: &Failure,
        err: &mut dyn Write,
    ) -> io::Result<()> {
        if self.format == Format::Text {
            self.answer(out, view)?;
            return self.failed(failure, out, err);
        }
        self.voice.say(Said::Failure(failure), err)?;
        self.voice
            .answer_failed(out, &Doc(view), |out| view.text(out))
    }

    /// `diagnostic` as a line of the document, for a value that carries
    /// diagnostics (a check's findings).
    pub fn line(&self, diagnostic: &dyn Diagnostic) -> Line {
        self.voice.line(Said::Error(diagnostic))
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
