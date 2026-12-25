//! Error and exit-code conventions shared by all commands.

pub const EXIT_OK: i32 = 0;
pub const EXIT_INTERNAL: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_UNSUPPORTED: i32 = 3;
pub const EXIT_VERIFY_FAILED: i32 = 4;

#[derive(Debug, Clone)]
pub struct AppError {
    pub code: i32,
    pub message: String,
    pub next: Option<String>,
}

impl AppError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            next: None,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(EXIT_USAGE, message)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(EXIT_UNSUPPORTED, message)
    }

    pub fn verification(message: impl Into<String>) -> Self {
        Self::new(EXIT_VERIFY_FAILED, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(EXIT_INTERNAL, message)
    }

    pub fn with_next(mut self, next: impl Into<String>) -> Self {
        self.next = Some(next.into());
        self
    }

    pub fn render(&self) -> String {
        match &self.next {
            Some(next) => format!("{}\nnext: {next}", self.message),
            None => self.message.clone(),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
