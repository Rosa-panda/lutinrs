//! Port of r188 `examples/jsm/loaders/lwo/LWO2Parser.js` (`parseBlock`).
//! The debugger calls are not ported.
use super::iff::IffParser;
use super::LwoError;

/// Chunks that LWO2Parser skips entirely (`reader.skip( length )`).
const SKIPPED: &[&str] = &[
    "ICON", "VMPA", "BBOX", "NORM", "PRE ", "POST", "KEY ", "SPAN", "TIME", "CLRS", "CLRA", "FILT",
    "DITH", "CONT", "BRIT", "SATR", "HUE ", "GAMM", "NEGA", "IFLT", "PFLT", "PROJ", "AXIS", "AAST",
    "PIXB", "AUVO", "STCK", "PROC", "VALU", "FUNC", "PNAM", "INAM", "GRST", "GREN", "GRPT", "FKEY",
    "IKEY", "CSYS", "OPAQ", "CMAP", "NLOC", "NZOM", "NVER", "NSRV", "NVSK", "NCRD", "WRPW", "WRPH",
    "NMOD", "NSEL", "NPRW", "NPLA", "NODS", "VERS", "ENUM", "TAG ", "OPAC", "CGMD", "CGTY", "CGST",
    "CGEN", "CGTS", "CGTE", "OSMP", "OMDE", "OUTR", "FLAG", "TRNL", "GLOW", "GVAL", "SHRP", "RFOP",
    "RSAN", "TROP", "RBLR", "TBLR", "CLRH", "CLRF", "ADTR", "LINE", "ALPH", "VCOL", "ENAB",
];

/// `LWO2Parser.parseBlock`.
pub(super) fn parse_block(iff: &mut IffParser<'_>) -> Result<(), LwoError> {
    let block_id = iff.reader.get_id_tag()?;
    let mut length = i64::from(iff.reader.get_uint32()?);
    if length > iff.reader.size() - iff.reader.offset {
        // LWO2 files may use 16-bit sub-chunk lengths.
        iff.reader.offset -= 4;
        length = i64::from(iff.reader.get_uint16()?);
    }
    let id = block_id.as_str();
    if id == "FORM" {
        iff.parse_form(length)?;
    } else if SKIPPED.contains(&id) {
        iff.reader.skip(length);
    } else {
        match id {
            "SURF" => iff.parse_surface_lwo2(length)?,
            "CLIP" => iff.parse_clip_lwo2(length)?,
            "AUVU" | "AUVN" => {
                iff.reader.skip(length - 1);
                iff.reader.get_variable_length_index()?;
            }
            "IMAP" => iff.reader.skip(2),
            "TMAP" => iff.reader.skip(length),
            "BLOK" => {}
            _ => {
                if !iff.parse_common_chunk(id, length)? {
                    iff.parse_unknown_chunk(id, length)?;
                }
            }
        }
    }
    iff.close_form_if_done();
    Ok(())
}
