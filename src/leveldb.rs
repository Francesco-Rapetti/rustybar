//! A value in a LevelDB, as Chromium keeps an app's localStorage, read in-process: the newest
//! write of a key among the tables (`.ldb`, their blocks with Snappy) and the log of the writes
//! after them (`.log`). Read-only, while the app has it open: a file a compaction takes away
//! while it's read makes the read fail, and the folder's change says when to read it again.

use std::path::Path;

/// The value of `key` in the LevelDB in `dir`, as its newest write left it: None if it isn't
/// there or was deleted. `Err` if the folder or one of its files can't be read.
pub fn get(dir: &Path, key: &[u8]) -> Result<Option<Vec<u8>>, ()> {
    let mut newest: Option<(u64, Option<Vec<u8>>)> = None;
    let mut take = |k: &[u8], seq: u64, value: Option<&[u8]>| {
        if k == key && newest.as_ref().is_none_or(|(s, _)| seq > *s) {
            newest = Some((seq, value.map(<[u8]>::to_vec)));
        }
    };
    for entry in std::fs::read_dir(dir).map_err(|_| ())?.flatten() {
        let path = entry.path();
        let table = match path.extension().and_then(|e| e.to_str()) {
            Some("ldb" | "sst") => true,
            Some("log") => false,
            _ => continue,
        };
        let data = std::fs::read(&path).map_err(|_| ())?;
        if table {
            read_table(&data, &mut take);
        } else {
            for record in log_records(&data) {
                read_batch(&record, &mut take);
            }
        }
    }
    Ok(newest.and_then(|(_, value)| value))
}

/// A number of LevelDB's (seven bits a byte, the lowest first) at `at`, and where what follows
/// starts.
fn varint(data: &[u8], mut at: usize) -> Option<(usize, usize)> {
    let mut n = 0usize;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(at)?;
        at += 1;
        n |= ((byte & 0x7f) as usize) << shift;
        if byte < 0x80 {
            return Some((n, at));
        }
    }
    None
}

fn le(bytes: &[u8]) -> usize {
    bytes.iter().rev().fold(0, |n, &b| n << 8 | b as usize)
}

/// A block compressed with Snappy (its raw format, as LevelDB writes it).
fn unsnappy(src: &[u8]) -> Option<Vec<u8>> {
    let (len, mut i) = varint(src, 0)?;
    let mut out = Vec::with_capacity(len.min(1 << 20));
    while i < src.len() {
        let tag = src[i];
        i += 1;
        if tag & 3 == 0 {
            // Bytes as they are, their count first (beyond 60, in the 1 to 4 bytes after)
            let mut n = (tag >> 2) as usize;
            if n >= 60 {
                let bytes = n - 59;
                n = le(src.get(i..i + bytes)?);
                i += bytes;
            }
            out.extend_from_slice(src.get(i..i + n + 1)?);
            i += n + 1;
            continue;
        }
        // A copy of bytes already out, from that far back
        let (n, back, size) = match tag & 3 {
            1 => (((tag >> 2) & 7) as usize + 4, ((tag as usize) >> 5) << 8 | *src.get(i)? as usize, 1),
            2 => ((tag >> 2) as usize + 1, le(src.get(i..i + 2)?), 2),
            _ => ((tag >> 2) as usize + 1, le(src.get(i..i + 4)?), 4),
        };
        i += size;
        if back == 0 || back > out.len() {
            return None;
        }
        for _ in 0..n {
            out.push(out[out.len() - back]);
        }
    }
    (out.len() == len).then_some(out)
}

/// The block at `offset`, `size` long, of a table: as it is, or out of Snappy.
fn block(data: &[u8], offset: usize, size: usize) -> Option<Vec<u8>> {
    let raw = data.get(offset..offset.checked_add(size)?)?;
    match data.get(offset + size)? {
        0 => Some(raw.to_vec()),
        1 => unsnappy(raw),
        _ => None,
    }
}

/// The entries of a block: each key shares the start of the one before.
fn entries(block: &[u8]) -> Option<Vec<(Vec<u8>, &[u8])>> {
    let restarts = le(block.get(block.len().checked_sub(4)?..)?);
    let end = block.len().checked_sub(4 + 4 * restarts)?;
    let (mut i, mut key, mut out) = (0, Vec::new(), Vec::new());
    while i < end {
        let (shared, j) = varint(block, i)?;
        let (own, j) = varint(block, j)?;
        let (len, j) = varint(block, j)?;
        key.truncate(shared);
        key.extend_from_slice(block.get(j..j + own)?);
        out.push((key.clone(), block.get(j + own..j + own + len)?));
        i = j + own + len;
    }
    Some(out)
}

/// Gives `take` the writes in a table: key, sequence number, value (None for a deletion).
fn read_table(data: &[u8], take: &mut impl FnMut(&[u8], u64, Option<&[u8]>)) {
    const MAGIC: u64 = 0xdb47_7524_8b80_fb57;
    let Some(footer) = data.len().checked_sub(48).map(|at| &data[at..]) else { return };
    if footer[40..] != MAGIC.to_le_bytes() {
        return;
    }
    let handle = |bytes: &[u8], at: usize| -> Option<(usize, usize, usize)> {
        let (offset, at) = varint(bytes, at)?;
        let (size, at) = varint(bytes, at)?;
        Some((offset, size, at))
    };
    let Some((offset, size)) = handle(footer, 0).and_then(|(_, _, at)| handle(footer, at)).map(|(o, s, _)| (o, s)) else { return };
    let Some(index) = block(data, offset, size) else { return };
    for (_, value) in entries(&index).unwrap_or_default() {
        let Some(found) = handle(value, 0).and_then(|(o, s, _)| block(data, o, s)) else { continue };
        for (key, value) in entries(&found).unwrap_or_default() {
            // The key, then 8 bytes: the sequence number and the kind of write
            let Some(at) = key.len().checked_sub(8) else { continue };
            let tag = u64::from_le_bytes(key[at..].try_into().unwrap_or_default());
            take(&key[..at], tag >> 8, (tag & 0xff == 1).then_some(value));
        }
    }
}

/// The records in a log: in blocks of 32 KiB, each in one piece or in several. One left halfway
/// by a write still going on is left out.
fn log_records(data: &[u8]) -> Vec<Vec<u8>> {
    const BLOCK: usize = 32 * 1024;
    let (mut i, mut out, mut record) = (0, Vec::new(), Vec::new());
    while i + 7 <= data.len() {
        let left = BLOCK - i % BLOCK;
        if left < 7 {
            i += left;
            continue;
        }
        let len = data[i + 4] as usize | (data[i + 5] as usize) << 8;
        let kind = data[i + 6];
        let Some(piece) = data.get(i + 7..i + 7 + len) else { break };
        match kind {
            // Whole; the first piece; one in the middle; the last
            1 => out.push(piece.to_vec()),
            2 => record = piece.to_vec(),
            3 => record.extend_from_slice(piece),
            4 => {
                record.extend_from_slice(piece);
                out.push(std::mem::take(&mut record));
            }
            // The rest of the block is empty
            _ => {
                i += left;
                continue;
            }
        }
        i += 7 + len;
    }
    out
}

/// Gives `take` the writes in a record of the log: a batch, numbered from its first.
fn read_batch(record: &[u8], take: &mut impl FnMut(&[u8], u64, Option<&[u8]>)) -> Option<()> {
    let seq = u64::from_le_bytes(record.get(..8)?.try_into().ok()?);
    let count = u32::from_le_bytes(record.get(8..12)?.try_into().ok()?);
    let mut i = 12;
    for n in 0..count as u64 {
        let kind = *record.get(i)?;
        let (len, j) = varint(record, i + 1)?;
        let key = record.get(j..j + len)?;
        i = j + len;
        let value = if kind == 1 {
            let (len, j) = varint(record, i)?;
            i = j + len;
            Some(record.get(j..j + len)?)
        } else {
            None
        };
        take(key, seq + n, value);
    }
    Some(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn push_varint(out: &mut Vec<u8>, mut n: usize) {
        while n >= 0x80 {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    /// A log with one batch per write, from sequence number `seq`: a key and its value, or None
    /// to delete it. Each batch in one record, unless it's bigger than a block.
    pub fn log(seq: u64, writes: &[(&[u8], Option<&[u8]>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (n, (key, value)) in writes.iter().enumerate() {
            let mut batch = (seq + n as u64).to_le_bytes().to_vec();
            batch.extend_from_slice(&1u32.to_le_bytes());
            batch.push(value.is_some() as u8);
            push_varint(&mut batch, key.len());
            batch.extend_from_slice(key);
            if let Some(value) = value {
                push_varint(&mut batch, value.len());
                batch.extend_from_slice(value);
            }
            let pieces: Vec<&[u8]> = batch.chunks(20_000).collect();
            for (p, piece) in pieces.iter().enumerate() {
                let left = 32 * 1024 - out.len() % (32 * 1024);
                if left < 7 + piece.len() {
                    out.resize(out.len() + left, 0);
                }
                let kind = match (p, pieces.len()) {
                    (_, 1) => 1,
                    (0, _) => 2,
                    (p, n) if p + 1 == n => 4,
                    _ => 3,
                };
                out.extend_from_slice(&[0, 0, 0, 0, piece.len() as u8, (piece.len() >> 8) as u8, kind]);
                out.extend_from_slice(piece);
            }
        }
        out
    }

    /// A table with one block of `writes` (key, sequence number, value or None), with Snappy or
    /// without.
    fn table(writes: &[(&[u8], u64, Option<&[u8]>)], snappy: bool) -> Vec<u8> {
        let mut raw = Vec::new();
        for (key, seq, value) in writes {
            let mut internal = key.to_vec();
            internal.extend_from_slice(&(seq << 8 | value.is_some() as u64).to_le_bytes());
            let value = value.unwrap_or_default();
            push_varint(&mut raw, 0);
            push_varint(&mut raw, internal.len());
            push_varint(&mut raw, value.len());
            raw.extend_from_slice(&internal);
            raw.extend_from_slice(value);
        }
        raw.extend_from_slice(&0u32.to_le_bytes());
        raw.extend_from_slice(&1u32.to_le_bytes());
        let mut data = if snappy {
            // All of it as bytes as they are: their count, less one, in the 2 bytes after
            let mut out = Vec::new();
            push_varint(&mut out, raw.len());
            out.extend_from_slice(&[61 << 2, (raw.len() - 1) as u8, ((raw.len() - 1) >> 8) as u8]);
            out.extend_from_slice(&raw);
            out
        } else {
            raw
        };
        let size = data.len();
        data.extend_from_slice(&[snappy as u8, 0, 0, 0, 0]);
        let mut index = vec![0, 1];
        let mut handle = Vec::new();
        push_varint(&mut handle, 0);
        push_varint(&mut handle, size);
        push_varint(&mut index, handle.len());
        index.push(b'z');
        index.extend_from_slice(&handle);
        index.extend_from_slice(&0u32.to_le_bytes());
        index.extend_from_slice(&1u32.to_le_bytes());
        let at = data.len();
        data.extend_from_slice(&index);
        data.extend_from_slice(&[0, 0, 0, 0, 0]);
        let mut footer = vec![0, 0];
        push_varint(&mut footer, at);
        push_varint(&mut footer, index.len());
        footer.resize(40, 0);
        footer.extend_from_slice(&0xdb47_7524_8b80_fb57u64.to_le_bytes());
        data.extend_from_slice(&footer);
        data
    }

    #[test]
    fn reads_snappy() {
        // "abc" as it is, then 6 bytes copied from 3 back
        assert_eq!(unsnappy(&[9, 2 << 2, b'a', b'b', b'c', (6 - 4) << 2 | 1, 3]).as_deref(), Some(&b"abcabcabc"[..]));
        // A copy from before the start; a length that isn't the one said
        assert_eq!(unsnappy(&[3, 0 << 2, b'a', 1 << 2 | 1, 2]), None);
        assert_eq!(unsnappy(&[5, 2 << 2, b'a', b'b', b'c']), None);
    }

    #[test]
    fn finds_the_newest_write() {
        let dir = std::env::temp_dir().join(format!("rustybar-leveldb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(get(&dir, b"k"), Ok(None));
        // In a table with Snappy and in one without, then in the log
        std::fs::write(dir.join("000005.ldb"), table(&[(b"a", 1, Some(b"x")), (b"k", 2, Some(b"old"))], true)).unwrap();
        std::fs::write(dir.join("000007.ldb"), table(&[(b"k", 5, Some(b"newer"))], false)).unwrap();
        assert_eq!(get(&dir, b"k"), Ok(Some(b"newer".to_vec())));
        assert_eq!(get(&dir, b"a"), Ok(Some(b"x".to_vec())));
        let big = vec![b'v'; 50_000];
        std::fs::write(dir.join("000008.log"), log(9, &[(b"k", Some(b"newest")), (b"b", Some(&big))])).unwrap();
        assert_eq!(get(&dir, b"k"), Ok(Some(b"newest".to_vec())));
        // A value across blocks of the log
        assert_eq!(get(&dir, b"b"), Ok(Some(big.clone())));
        // Deleted; a write left halfway at the end isn't one
        let mut writes = log(20, &[(b"k", None)]);
        let halfway = log(21, &[(b"k", Some(b"halfway"))]);
        writes.extend_from_slice(&halfway[..halfway.len() - 3]);
        std::fs::write(dir.join("000008.log"), writes).unwrap();
        assert_eq!(get(&dir, b"k"), Ok(None));
        assert_eq!(get(&dir.join("gone"), b"k"), Err(()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
