//! Port of r188 `examples/jsm/loaders/lwo/LWO3Parser.js` (`parseBlock`).
//! The debugger calls are not ported.
use super::iff::{IffParser, IffValue};
use super::LwoError;

/// Chunks that LWO3Parser skips entirely (`reader.skip( length )`).
const SKIPPED: &[&str] = &[
    "ICON", "VMPA", "BBOX", "NORM", "PRE ", "POST", "KEY ", "SPAN", "TIME", "CLRS", "CLRA", "FILT",
    "DITH", "CONT", "BRIT", "SATR", "HUE ", "GAMM", "NEGA", "IFLT", "PFLT", "PROJ", "AXIS", "AAST",
    "PIXB", "STCK", "VALU", "PNAM", "INAM", "GRST", "GREN", "GRPT", "FKEY", "IKEY", "CSYS", "OPAQ",
    "CMAP", "NLOC", "NZOM", "NVER", "NSRV", "NCRD", "NMOD", "NSEL", "NPRW", "NPLA", "VERS", "ENUM",
    "TAG ", "CGMD", "CGTY", "CGST", "CGEN", "CGTS", "CGTE", "OSMP", "OMDE", "OUTR", "FLAG", "TRNL",
    "SHRP", "RFOP", "RSAN", "TROP", "RBLR", "TBLR", "CLRH", "CLRF", "ADTR", "GLOW", "LINE", "ALPH",
    "VCOL", "ENAB",
];

/// `LWO3Parser.parseBlock`.
pub(super) fn parse_block(iff: &mut IffParser<'_>) -> Result<(), LwoError> {
    let block_id = iff.reader.get_id_tag()?;
    let length = i64::from(iff.reader.get_uint32()?);
    let id = block_id.as_str();
    if id == "FORM" {
        iff.parse_form(length)?;
    } else if SKIPPED.contains(&id) {
        iff.reader.skip(length);
    } else if id == "IMAP" {
        let v = iff.reader.get_uint32()?;
        iff.set_surface_attribute("imageMapIndex", IffValue::Number(f64::from(v)))?;
    } else if !iff.parse_common_chunk(id, length)? {
        iff.parse_unknown_chunk(id, length)?;
    }
    iff.close_form_if_done();
    Ok(())
}
