//! Header / Meta1 (objects) / Meta2 (fields) blocks of the binary DSON format.
//!
//! Layout reference: robojumper/DarkestDungeonSaveEditor `docs/dson.md` (MIT).

use super::DsonError;

pub const MAGIC: [u8; 4] = [0x01, 0xB1, 0x00, 0x00];
pub const HEADER_SIZE: usize = 64;

pub fn read_u32(buf: &[u8], off: usize) -> Result<u32, DsonError> {
    buf.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(DsonError::Eof(off))
}

pub fn read_i32(buf: &[u8], off: usize) -> Result<i32, DsonError> {
    read_u32(buf, off).map(|v| v as i32)
}

pub fn read_f32(buf: &[u8], off: usize) -> Result<f32, DsonError> {
    read_u32(buf, off).map(f32::from_bits)
}

#[derive(Debug, Clone)]
pub struct Header {
    pub revision: u32,
    pub objects_num: u32,
    pub objects_offset: u32,
    pub fields_num: u32,
    pub fields_offset: u32,
    pub data_size: u32,
    pub data_offset: u32,
}

impl Header {
    pub fn parse(buf: &[u8]) -> Result<Self, DsonError> {
        if buf.len() < HEADER_SIZE {
            return Err(DsonError::NotDson);
        }
        if buf[0..4] != MAGIC {
            return Err(DsonError::NotDson);
        }
        let revision = read_u32(buf, 0x04)?;
        let header_len = read_u32(buf, 0x08)?;
        // 0x0C zeroes
        let _objects_size = read_u32(buf, 0x10)?;
        let objects_num = read_u32(buf, 0x14)?;
        let objects_offset = read_u32(buf, 0x18)?;
        // 0x1C..0x2C zeroes (2x u64)
        let fields_num = read_u32(buf, 0x2C)?;
        let fields_offset = read_u32(buf, 0x30)?;
        // 0x34 zeroes
        let data_size = read_u32(buf, 0x38)?;
        let data_offset = read_u32(buf, 0x3C)?;

        let h = Header {
            revision,
            objects_num,
            objects_offset,
            fields_num,
            fields_offset,
            data_size,
            data_offset,
        };

        let check = |what: &'static str, exp: u64, is: u64| {
            if exp == is {
                Ok(())
            } else {
                Err(DsonError::Format(format!("{what}: expected {exp}, found {is}")))
            }
        };
        check("header length", HEADER_SIZE as u64, header_len as u64)?;
        check("meta1 offset", header_len as u64, objects_offset as u64)?;
        check(
            "meta2 offset",
            objects_offset as u64 + objects_num as u64 * 16,
            fields_offset as u64,
        )?;
        check(
            "data offset",
            fields_offset as u64 + fields_num as u64 * 12,
            data_offset as u64,
        )?;
        if data_offset as u64 + data_size as u64 > buf.len() as u64 {
            return Err(DsonError::Eof(data_offset as usize + data_size as usize));
        }
        Ok(h)
    }
}

/// Meta1 entry: one per object.
#[derive(Debug, Clone)]
pub struct ObjectInfo {
    #[allow(dead_code)]
    pub parent: i32,
    pub field: u32,
    pub num_direct_children: u32,
    #[allow(dead_code)]
    pub num_all_children: u32,
}

pub fn parse_objects(buf: &[u8], h: &Header) -> Result<Vec<ObjectInfo>, DsonError> {
    let mut v = Vec::with_capacity(h.objects_num as usize);
    for i in 0..h.objects_num as usize {
        let o = h.objects_offset as usize + i * 16;
        v.push(ObjectInfo {
            parent: read_i32(buf, o)?,
            field: read_u32(buf, o + 4)?,
            num_direct_children: read_u32(buf, o + 8)?,
            num_all_children: read_u32(buf, o + 12)?,
        });
    }
    Ok(v)
}

/// Meta2 entry: one per field.
#[derive(Debug, Clone)]
pub struct FieldInfo {
    pub name_hash: i32,
    pub offset: u32,
    pub field_info: u32,
}

impl FieldInfo {
    pub fn is_object(&self) -> bool {
        self.field_info & 1 == 1
    }
    /// Name length including the trailing `\0`.
    pub fn name_length(&self) -> usize {
        ((self.field_info >> 2) & 0x1FF) as usize
    }
    pub fn object_index(&self) -> Option<usize> {
        self.is_object()
            .then(|| ((self.field_info >> 11) & 0xF_FFFF) as usize)
    }
}

pub fn parse_fields(buf: &[u8], h: &Header) -> Result<Vec<FieldInfo>, DsonError> {
    let mut v = Vec::with_capacity(h.fields_num as usize);
    for i in 0..h.fields_num as usize {
        let o = h.fields_offset as usize + i * 12;
        v.push(FieldInfo {
            name_hash: read_i32(buf, o)?,
            offset: read_u32(buf, o + 4)?,
            // The top bit is garbage in some game-written files.
            field_info: read_u32(buf, o + 8)? & !0x8000_0000,
        });
    }
    Ok(v)
}

/// The game's string hash (`hash = hash * 53 + byte`, wrapping i32).
pub fn name_hash(s: &str) -> i32 {
    s.bytes()
        .fold(0i32, |h, b| h.wrapping_mul(53).wrapping_add(b as i32))
}
