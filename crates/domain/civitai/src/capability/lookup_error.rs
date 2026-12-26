// Give each read-only lookup its own error type while keeping diagnostics and
// redaction consistent. The hash lookup retains its original failure wording.
macro_rules! define {
    ($operation:literal) => {
        super::lookup_error::define!($operation, " request failed");
    };
    ($operation:literal, $failure:literal $(, $invalid:ident)?) => {
        pub enum Error {
            $($invalid(&'static str),)?
            Exchange(reqwest::Error),
            /// Reading the response body failed after receiving the HTTP status.
            BodyRead {
                status: reqwest::StatusCode,
                source: reqwest::Error,
            },
            Response {
                status: reqwest::StatusCode,
                body: String,
            },
            Decode {
                source: serde_json::Error,
                body: String,
            },
        }

        impl Error {
            pub fn status(&self) -> Option<reqwest::StatusCode> {
                match self {
                    Self::Response { status, .. } | Self::BodyRead { status, .. } => Some(*status),
                    _ => None,
                }
            }

            pub fn raw_body(&self) -> Option<&str> {
                match self {
                    Self::Response { body, .. } | Self::Decode { body, .. } => Some(body),
                    _ => None,
                }
            }
        }

        impl std::fmt::Debug for Error {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(self, formatter)
            }
        }

        impl std::fmt::Display for Error {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self {
                    $(Self::$invalid(field) => write!(
                        formatter, concat!("Civitai ", $operation, " field `{}` is invalid"), field
                    ),)?
                    Self::BodyRead { status, .. } => {
                        write!(
                            formatter,
                            "Civitai response body read failed after HTTP {status}"
                        )
                    }
                    Self::Exchange(_) => {
                        formatter.write_str(concat!("Civitai ", $operation, $failure))
                    }
                    Self::Response { status, .. } => {
                        write!(
                            formatter,
                            concat!("Civitai ", $operation, " returned HTTP {}"),
                            status
                        )
                    }
                    Self::Decode { .. } => formatter.write_str(concat!(
                        "Civitai ",
                        $operation,
                        " returned invalid JSON"
                    )),
                }
            }
        }

        impl std::error::Error for Error {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                match self {
                    $(Self::$invalid(_) => None,)?
                    Self::BodyRead { source, .. } => Some(source),
                    Self::Exchange(source) => Some(source),
                    Self::Decode { source, .. } => Some(source),
                    Self::Response { .. } => None,
                }
            }
        }
    };
}

pub(super) use define;
