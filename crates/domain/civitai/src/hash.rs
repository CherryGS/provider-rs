use std::{error, fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Blake3Hash([u8; 32]);

impl Blake3Hash {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub const fn into_bytes(self) -> [u8; 32] {
        self.0
    }
}

impl From<[u8; 32]> for Blake3Hash {
    fn from(value: [u8; 32]) -> Self {
        Self::from_bytes(value)
    }
}

impl FromStr for Blake3Hash {
    type Err = ParseBlake3HashError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() != 64 {
            return Err(ParseBlake3HashError::InvalidLength);
        }

        let mut bytes = [0; 32];
        let (pairs, _) = value.as_bytes().as_chunks::<2>();
        for (byte, &[high, low]) in bytes.iter_mut().zip(pairs) {
            let high = decode_hex_digit(high).ok_or(ParseBlake3HashError::InvalidCharacter)?;
            let low = decode_hex_digit(low).ok_or(ParseBlake3HashError::InvalidCharacter)?;
            *byte = (high << 4) | low;
        }

        Ok(Self(bytes))
    }
}

impl fmt::Display for Blake3Hash {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(formatter, "{byte:02X}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseBlake3HashError {
    InvalidLength,
    InvalidCharacter,
}

impl fmt::Display for ParseBlake3HashError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength => {
                formatter.write_str("BLAKE3 hash must contain 64 hexadecimal characters")
            }
            Self::InvalidCharacter => {
                formatter.write_str("BLAKE3 hash contains a non-hexadecimal character")
            }
        }
    }
}

impl error::Error for ParseBlake3HashError {}

const fn decode_hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}
