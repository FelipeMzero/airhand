//! Minimal ASN.1 BER encoder/decoder for LDAPv3 (RFC 4511).

use anyhow::{Result, bail};

pub const TAG_BOOLEAN: u8 = 0x01;
pub const TAG_INTEGER: u8 = 0x02;
pub const TAG_OCTET_STRING: u8 = 0x04;
pub const TAG_ENUMERATED: u8 = 0x0A;
pub const TAG_SEQUENCE: u8 = 0x30;
pub const TAG_SET: u8 = 0x31;

// LDAPv3 Application tags (RFC 4511)
pub const APP_BIND_REQUEST: u8 = 0x60;
pub const APP_BIND_RESPONSE: u8 = 0x61;
pub const APP_UNBIND_REQUEST: u8 = 0x42;
pub const APP_SEARCH_REQUEST: u8 = 0x63;
pub const APP_SEARCH_RESULT_ENTRY: u8 = 0x64;
pub const APP_SEARCH_RESULT_DONE: u8 = 0x65;
pub const APP_SEARCH_RESULT_REF: u8 = 0x73;

pub fn encode_length(len: usize, out: &mut Vec<u8>) {
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else if len <= 0xFF_FFFF {
        out.push(0x83);
        let b = (len as u32).to_be_bytes();
        out.extend_from_slice(&b[1..]);
    } else {
        out.push(0x84);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
}

pub fn encode_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + value.len());
    out.push(tag);
    encode_length(value.len(), &mut out);
    out.extend_from_slice(value);
    out
}

pub fn encode_int(n: i64) -> Vec<u8> {
    encode_int_with_tag(TAG_INTEGER, n)
}

pub fn encode_enum(n: i64) -> Vec<u8> {
    encode_int_with_tag(TAG_ENUMERATED, n)
}

fn encode_int_with_tag(tag: u8, n: i64) -> Vec<u8> {
    let bytes = n.to_be_bytes();
    let mut start = 0;
    while start < 7 {
        let b0 = bytes[start];
        let b1 = bytes[start + 1];
        if (b0 == 0x00 && (b1 & 0x80) == 0) || (b0 == 0xFF && (b1 & 0x80) != 0) {
            start += 1;
        } else {
            break;
        }
    }
    encode_tlv(tag, &bytes[start..])
}

pub fn encode_bool(v: bool) -> Vec<u8> {
    encode_tlv(TAG_BOOLEAN, &[if v { 0xFF } else { 0x00 }])
}

pub fn encode_octet_string(s: &[u8]) -> Vec<u8> {
    encode_tlv(TAG_OCTET_STRING, s)
}

pub fn encode_sequence(items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for it in items {
        body.extend_from_slice(it);
    }
    encode_tlv(TAG_SEQUENCE, &body)
}

pub fn encode_constructed(tag: u8, items: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = items.iter().map(Vec::len).sum();
    let mut body = Vec::with_capacity(total);
    for it in items {
        body.extend_from_slice(it);
    }
    encode_tlv(tag, &body)
}

/// LDAP search filter AST (RFC 4511 §4.5.1).
#[derive(Debug, Clone)]
pub enum Filter {
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Eq(String, String),
    Present(String),
}

impl Filter {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Filter::And(list) => {
                let parts: Vec<Vec<u8>> = list.iter().map(Filter::encode).collect();
                encode_constructed(0xA0, &parts)
            }
            Filter::Or(list) => {
                let parts: Vec<Vec<u8>> = list.iter().map(Filter::encode).collect();
                encode_constructed(0xA1, &parts)
            }
            Filter::Eq(attr, val) => {
                encode_constructed(
                    0xA3,
                    &[
                        encode_octet_string(attr.as_bytes()),
                        encode_octet_string(val.as_bytes()),
                    ],
                )
            }
            Filter::Present(attr) => encode_tlv(0x87, attr.as_bytes()),
        }
    }
}

/// Cursor over a BER-encoded byte slice.
pub struct BerReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> BerReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }

    pub fn read_tlv(&mut self) -> Result<(u8, &'a [u8])> {
        if self.pos >= self.buf.len() {
            bail!("unexpected EOF reading BER tag");
        }
        let tag = self.buf[self.pos];
        self.pos += 1;
        if self.pos >= self.buf.len() {
            bail!("unexpected EOF reading BER length");
        }
        let first = self.buf[self.pos];
        self.pos += 1;
        let len: usize = if first < 0x80 {
            first as usize
        } else {
            let count = (first & 0x7F) as usize;
            if count == 0 || count > 4 {
                bail!("unsupported BER length encoding: 0x{first:02x}");
            }
            if self.pos + count > self.buf.len() {
                bail!("unexpected EOF reading multi-byte BER length");
            }
            let mut v = 0usize;
            for &b in &self.buf[self.pos..self.pos + count] {
                v = (v << 8) | (b as usize);
            }
            self.pos += count;
            v
        };
        if self.pos + len > self.buf.len() {
            bail!(
                "BER value truncated: need {len} bytes, have {}",
                self.buf.len() - self.pos
            );
        }
        let val = &self.buf[self.pos..self.pos + len];
        self.pos += len;
        Ok((tag, val))
    }

    pub fn read_int(&mut self) -> Result<i64> {
        let (tag, val) = self.read_tlv()?;
        if tag != TAG_INTEGER && tag != TAG_ENUMERATED {
            bail!("expected INTEGER/ENUMERATED, got tag 0x{tag:02x}");
        }
        decode_int_bytes(val)
    }

    pub fn read_string(&mut self) -> Result<String> {
        let (tag, val) = self.read_tlv()?;
        if tag != TAG_OCTET_STRING {
            bail!("expected OCTET STRING, got tag 0x{tag:02x}");
        }
        Ok(String::from_utf8_lossy(val).into_owned())
    }
}

pub fn decode_int_bytes(val: &[u8]) -> Result<i64> {
    if val.is_empty() || val.len() > 8 {
        bail!("invalid BER integer length {}", val.len());
    }
    let mut acc: i64 = if (val[0] & 0x80) != 0 { -1 } else { 0 };
    for &b in val {
        acc = (acc << 8) | (b as i64);
    }
    Ok(acc)
}
