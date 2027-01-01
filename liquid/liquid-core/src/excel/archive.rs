use flate2::{Compression, Crc, write::DeflateEncoder};
use std::io::Write;

const LARGE: &str = "The workbook is too large for this Excel export. Choose CSV.";

pub(super) struct Part {
    data: DeflateEncoder<Vec<u8>>,
    crc: Crc,
}

impl Part {
    pub(super) fn new() -> Self {
        Self {
            data: DeflateEncoder::new(Vec::new(), Compression::fast()),
            crc: Crc::new(),
        }
    }

    pub(super) fn push(&mut self, xml: &str) -> Result<(), String> {
        if xml.len() > (u32::MAX - self.crc.amount()) as usize {
            return Err(LARGE.into());
        }
        self.crc.update(xml.as_bytes());
        self.data
            .write_all(xml.as_bytes())
            .map_err(|error| error.to_string())
    }
}

fn size(data: &[u8]) -> Result<u32, String> {
    u32::try_from(data.len()).map_err(|_| LARGE.into())
}

pub(super) fn package(sheet: Part, files: [(&str, String); 5]) -> Result<Vec<u8>, String> {
    let mut zip = Vec::new();
    let mut index = Vec::new();
    let parts = files.into_iter().map(|(name, xml)| {
        let mut part = Part::new();
        part.push(&xml)?;
        Ok::<_, String>((name, part))
    });
    for entry in parts.chain([Ok(("xl/worksheets/sheet1.xml", sheet))]) {
        let (name, Part { data, crc }) = entry?;
        let data = data.finish().map_err(|error| error.to_string())?;
        let offset = size(&zip)?;
        let mut header = Vec::new();
        for word in [20_u16, 0, 8, 0, 33] {
            header.extend(word.to_le_bytes());
        }
        for word in [crc.sum(), size(&data)?, crc.amount()] {
            header.extend(word.to_le_bytes());
        }
        header.extend(u16::try_from(name.len()).map_err(|_| LARGE)?.to_le_bytes());
        header.extend([0; 2]);
        zip.extend(b"PK\x03\x04");
        zip.extend(&header);
        zip.extend(name.as_bytes());
        zip.extend(data);
        index.extend(b"PK\x01\x02\x14\x00");
        index.extend(header);
        index.extend([0; 10]);
        index.extend(offset.to_le_bytes());
        index.extend(name.as_bytes());
    }
    let start = size(&zip)?;
    let length = size(&index)?;
    zip.extend(index);
    zip.extend(b"PK\x05\x06\0\0\0\0\x06\0\x06\0");
    zip.extend(length.to_le_bytes());
    zip.extend(start.to_le_bytes());
    zip.extend([0; 2]);
    size(&zip)?;
    Ok(zip)
}
