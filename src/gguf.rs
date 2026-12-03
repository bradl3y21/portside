//! Minimal GGUF reader: header, metadata and tensor table.
//!
//! Sizes are derived from tensor offsets rather than a quant table, so any
//! quantization works without knowing its block layout.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Tensor {
    pub name: String,
    pub dims: Vec<u64>,
    pub ggml_type: u32,
    pub offset: u64,
    pub size: u64,
}

#[derive(Debug)]
pub struct Gguf {
    pub version: u32,
    pub tensors: Vec<Tensor>,
    pub strings: BTreeMap<String, String>,
    pub ints: BTreeMap<String, u64>,
    pub data_start: u64,
    pub file_size: u64,
}

fn read_exact(r: &mut impl Read, buf: &mut [u8]) -> io::Result<()> {
    r.read_exact(buf)
}

fn u32le(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    read_exact(r, &mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn u64le(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0u8; 8];
    read_exact(r, &mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_string(r: &mut impl Read) -> io::Result<String> {
    let n = u64le(r)?;
    if n > 1 << 20 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "string too long"));
    }
    let mut buf = vec![0u8; n as usize];
    read_exact(r, &mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[derive(Debug, Clone)]
enum Val {
    Str(String),
    Int(u64),
    Other,
}

/// Read one metadata value. Arrays are skipped (their elements are not scalars).
fn read_value(r: &mut impl Read, ty: u32) -> io::Result<Val> {
    match ty {
        0 => {
            let mut b = [0u8; 1];
            read_exact(r, &mut b)?;
            Ok(Val::Int(b[0] as u64))
        }
        1 => {
            let mut b = [0u8; 1];
            read_exact(r, &mut b)?;
            Ok(Val::Int(b[0] as i8 as i64 as u64))
        }
        2 => {
            let mut b = [0u8; 2];
            read_exact(r, &mut b)?;
            Ok(Val::Int(u16::from_le_bytes(b) as u64))
        }
        3 => {
            let mut b = [0u8; 2];
            read_exact(r, &mut b)?;
            Ok(Val::Int(i16::from_le_bytes(b) as i64 as u64))
        }
        4 => {
            let mut b = [0u8; 4];
            read_exact(r, &mut b)?;
            Ok(Val::Int(u32::from_le_bytes(b) as u64))
        }
        5 => {
            let mut b = [0u8; 4];
            read_exact(r, &mut b)?;
            Ok(Val::Int(i32::from_le_bytes(b) as i64 as u64))
        }
        6 => {
            let mut b = [0u8; 4];
            read_exact(r, &mut b)?;
            Ok(Val::Other)
        }
        7 => {
            let mut b = [0u8; 1];
            read_exact(r, &mut b)?;
            Ok(Val::Int(b[0] as u64))
        }
        8 => Ok(Val::Str(read_string(r)?)),
        9 => {
            let elem_ty = u32le(r)?;
            let count = u64le(r)?;
            if count > 1 << 26 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "array too long"));
            }
            for _ in 0..count {
                read_value(r, elem_ty)?;
            }
            Ok(Val::Other)
        }
        10 | 11 => Ok(Val::Int(u64le(r)?)),
        12 => {
            let mut b = [0u8; 8];
            read_exact(r, &mut b)?;
            Ok(Val::Other)
        }
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown gguf value type {other}"),
        )),
    }
}

pub fn read(path: &Path) -> io::Result<Gguf> {
    let file_size = std::fs::metadata(path)?.len();
    let mut r = BufReader::new(File::open(path)?);

    let mut magic = [0u8; 4];
    read_exact(&mut r, &mut magic)?;
    if &magic != b"GGUF" {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a GGUF file"));
    }
    let version = u32le(&mut r)?;
    let n_tensors = u64le(&mut r)?;
    let n_kv = u64le(&mut r)?;
    if n_tensors > 100_000 || n_kv > 1_000_000 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "implausible header"));
    }

    let mut strings = BTreeMap::new();
    let mut ints = BTreeMap::new();
    for _ in 0..n_kv {
        let key = read_string(&mut r)?;
        let ty = u32le(&mut r)?;
        match read_value(&mut r, ty)? {
            Val::Str(s) => {
                strings.insert(key, s);
            }
            Val::Int(i) => {
                ints.insert(key, i);
            }
            Val::Other => {}
        }
    }

    let alignment = ints.get("general.alignment").copied().unwrap_or(32) as u64;

    let mut tensors = Vec::with_capacity(n_tensors as usize);
    for _ in 0..n_tensors {
        let name = read_string(&mut r)?;
        let n_dims = u32le(&mut r)? as usize;
        let mut dims = Vec::with_capacity(n_dims.min(4));
        for _ in 0..n_dims {
            dims.push(u64le(&mut r)?);
        }
        let ggml_type = u32le(&mut r)?;
        let offset = u64le(&mut r)?;
        tensors.push(Tensor {
            name,
            dims,
            ggml_type,
            offset,
            size: 0,
        });
    }

    let header_end = r.stream_position()?;
    let data_start = (header_end + alignment - 1) / alignment * alignment;

    // size from the next tensor's offset, which needs no quant table
    let mut order: Vec<usize> = (0..tensors.len()).collect();
    order.sort_by_key(|&i| tensors[i].offset);
    for w in 0..order.len() {
        let i = order[w];
        let end = if w + 1 < order.len() {
            tensors[order[w + 1]].offset
        } else {
            file_size.saturating_sub(data_start)
        };
        tensors[i].size = end.saturating_sub(tensors[i].offset);
    }

    Ok(Gguf {
        version,
        tensors,
        strings,
        ints,
        data_start,
        file_size,
    })
}

pub fn type_name(t: u32) -> &'static str {
    match t {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        6 => "Q5_0",
        7 => "Q5_1",
        8 => "Q8_0",
        9 => "Q8_1",
        10 => "Q2_K",
        11 => "Q3_K",
        12 => "Q4_K",
        13 => "Q5_K",
        14 => "Q6_K",
        15 => "Q8_K",
        16 => "IQ2_XXS",
        17 => "IQ2_XS",
        18 => "IQ3_XXS",
        19 => "IQ1_S",
        20 => "IQ4_NL",
        21 => "IQ3_S",
        22 => "IQ2_S",
        23 => "IQ4_XS",
        24 => "I8",
        25 => "I16",
        26 => "I32",
        27 => "I64",
        28 => "F64",
        29 => "IQ1_M",
        30 => "BF16",
        34 => "TQ1_0",
        35 => "TQ2_0",
        39 => "MXFP4",
        42 => "Q2_0",
        _ => "?",
    }
}

impl Gguf {
    pub fn arch(&self) -> Option<&str> {
        self.strings.get("general.architecture").map(|s| s.as_str())
    }

    fn kv_u64(&self, suffix: &str) -> Option<u64> {
        if let Some(arch) = self.arch() {
            if let Some(v) = self.ints.get(&format!("{arch}.{suffix}")) {
                return Some(*v);
            }
        }
        self.ints.get(suffix).copied()
    }

    pub fn block_count(&self) -> Option<u64> {
        self.kv_u64("block_count")
    }

    pub fn expert_count(&self) -> Option<u64> {
        self.kv_u64("expert_count")
    }

    pub fn expert_used(&self) -> Option<u64> {
        self.kv_u64("expert_used_count")
    }

    pub fn embedding(&self) -> Option<u64> {
        self.kv_u64("embedding_length")
    }

    /// Expert tensors: (tensor count, bytes per expert per layer, total expert bytes).
    pub fn expert_summary(&self) -> Option<(u64, u64, u64)> {
        let ne = self.expert_count()?;
        if ne == 0 {
            return None;
        }
        let mut total = 0u64;
        let mut names = 0u64;
        let mut layers: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
        for t in &self.tensors {
            if t.name.contains("_exps") && t.dims.len() == 3 && t.dims[2] == ne {
                total += t.size;
                names += 1;
                if let Some(id) = t
                    .name
                    .strip_prefix("blk.")
                    .and_then(|s| s.split('.').next())
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    layers.insert(id);
                }
            }
        }
        if names == 0 {
            return None;
        }
        let n_layers = layers.len().max(1) as u64;
        Some((names, total / (n_layers * ne), total))
    }

    pub fn quant_mix(&self) -> BTreeMap<&'static str, u64> {
        let mut m = BTreeMap::new();
        for t in &self.tensors {
            *m.entry(type_name(t.ggml_type)).or_insert(0) += 1;
        }
        m
    }
}
