//! The shared color model (kinds and spans), the `Analyzer` trait, and the
//! manager that tries each analyzer in turn.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticKind {
    Comment,
    Keyword,
    String,
    Number,
    Function,
    Method,
    Type,
    Variable,
    Parameter,
    Property,
    Operator,
    Builtin,
    Boolean,
    Character,
    Macro,
    Attribute,
    Punctuation,
    Lifetime,
    Invalid,
    Emphasis,
    Strong,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct SemanticSpan {
    pub line: usize,
    pub start: usize,
    pub length: usize,
    pub kind: SemanticKind,
}

#[derive(Debug, Clone)]
pub struct SemanticModel {
    pub spans: Vec<SemanticSpan>,
}

pub enum AnalyzerResult {
    Success(SemanticModel),
    Unsupported,
}

pub trait Analyzer {
    fn name(&self) -> &str;

    fn supports(&self, language: &str) -> bool;

    fn analyze(
        &mut self,
        path: &Path,
        source: &str,
    ) -> Result<AnalyzerResult, Box<dyn std::error::Error>>;
}
pub struct AnalyzerManager {
    analyzers: Vec<Box<dyn Analyzer>>,
}

impl AnalyzerManager {
    pub fn new() -> Self {
        Self {
            analyzers: Vec::new(),
        }
    }

    pub fn add(&mut self, analyzer: Box<dyn Analyzer>) {
        self.analyzers.push(analyzer);
    }

    pub fn analyze(
        &mut self,
        language: &str,
        path: &Path,
        source: &str,
    ) -> Result<Option<SemanticModel>, Box<dyn std::error::Error>> {
        let mut last_error = None;

        for analyzer in &mut self.analyzers {
            if !analyzer.supports(language) {
                continue;
            }

            debug!("jz: trying analyzer: {}", analyzer.name());

            match analyzer.analyze(path, source) {
                Ok(AnalyzerResult::Success(model)) => {
                    debug!("jz: analyzer succeeded: {}", analyzer.name());

                    return Ok(Some(model));
                }

                Ok(AnalyzerResult::Unsupported) => {
                    debug!("jz: analyzer unsupported: {}", analyzer.name());
                }

                Err(error) => {
                    debug!("jz: analyzer failed: {}: {error}", analyzer.name());

                    last_error = Some(error);
                }
            }
        }

        match last_error {
            Some(error) => Err(error),
            None => Ok(None),
        }
    }
}
