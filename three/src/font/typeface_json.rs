//! Serialize native outline data as the actual typeface JSON consumed by
//! FontLoader. The source-converter contract is pinned r188 TTFLoader.js
//! (baa0e68b) and FontLoader.js (3c2e3798). This exports represented metrics
//! and commands only, not a fabricated opentype metadata record.
use super::{Font,FontError,Outline,TTFLoader};
use crate::three_json::quote;
use std::fmt::Write;

// Preserve the previous serializer's stricter document output ceiling.
const MAX_BYTES:usize=32*1024*1024;
const MAX_GLYPHS:usize=100_000;
const MAX_COMMANDS:usize=1_000_000;
const MAX_GLYPH_COMMANDS:usize=4096;

fn finite_pair(p:[f64;2])->Result<[f64;2],FontError>{
    if p.iter().any(|x|!x.is_finite()){return Err(FontError::InvalidOutline);}
    Ok(p)
}
fn write_pair(out:&mut String,p:[f64;2])->Result<(),FontError>{
    let[x,y]=finite_pair(p)?;
    write!(out," {x:e} {y:e}").map_err(|_|FontError::TooLarge)
}
fn write_outline(commands:&[Outline])->Result<String,FontError>{
    if commands.len()>MAX_GLYPH_COMMANDS{return Err(FontError::TooLarge);}
    let mut out=String::new();let mut active=false;
    for command in commands{
        if !out.is_empty(){out.push(' ');}
        match *command{
            Outline::Move(p)=>{out.push('m');write_pair(&mut out,p)?;active=true;}
            Outline::Line(p) if active=>{out.push('l');write_pair(&mut out,p)?;}
            Outline::Quadratic{end,control} if active=>{
                out.push('q');write_pair(&mut out,end)?;write_pair(&mut out,control)?;
            }
            Outline::Cubic{end,first,second} if active=>{
                out.push('b');write_pair(&mut out,end)?;write_pair(&mut out,first)?;write_pair(&mut out,second)?;
            }
            Outline::Close if active=>{out.push('z');active=false;}
            _=>return Err(FontError::InvalidOutline),
        }
        if out.len()>MAX_BYTES{return Err(FontError::TooLarge);}
    }
    Ok(out)
}

impl Font{
    /// Serialize represented typeface metrics and glyph outlines for the
    /// existing native FontLoader and ordinary r188 endpoint-first outline
    /// convention. Decimal round-tripping retains native f64 values.
    /// The native parser's explicit z close command is retained; r188's
    /// own path consumer uses m/l/q/b and implicit closed shape filling.
    /// Missing original x bounds, descender, style and original source font
    /// metadata are deliberately omitted rather than fabricated.
    pub fn to_typeface_json(&self)->Result<String,FontError>{
        if self.family_name.len()>4096||self.glyphs.len()>MAX_GLYPHS{return Err(FontError::TooLarge);}
        if !self.resolution.is_finite()||self.resolution<=0.0
            ||!self.y_min.is_finite()||!self.y_max.is_finite()||self.y_max<self.y_min
            ||!self.underline_thickness.is_finite()||self.underline_thickness<0.0
            ||self.ascender.is_some_and(|n|!n.is_finite())
        {return Err(FontError::InvalidParameter);}
        let mut out=format!(
            "{{\"familyName\":{},\"resolution\":{:e},\"boundingBox\":{{\"yMin\":{:e},\"yMax\":{:e}}},\"underlineThickness\":{:e}",
            quote(&self.family_name),self.resolution,self.y_min,self.y_max,self.underline_thickness,
        );
        if let Some(value)=self.ascender{
            write!(&mut out,",\"ascender\":{value:e}").map_err(|_|FontError::TooLarge)?;
        }
        out.push_str(",\"glyphs\":{");
        let mut total=0usize;
        for(i,(character,glyph))in self.glyphs.iter().enumerate(){
            if !glyph.advance.is_finite(){return Err(FontError::InvalidParameter);}
            total=total.checked_add(glyph.outline.len()).filter(|&n|n<=MAX_COMMANDS).ok_or(FontError::TooLarge)?;
            let path=write_outline(&glyph.outline)?;
            if i!=0{out.push(',');}
            write!(&mut out,"{}:{{\"ha\":{:e}",quote(&character.to_string()),glyph.advance).map_err(|_|FontError::TooLarge)?;
            if !path.is_empty(){write!(&mut out,",\"o\":{}",quote(&path)).map_err(|_|FontError::TooLarge)?;}
            out.push('}');
            if out.len()>MAX_BYTES{return Err(FontError::TooLarge);}
        }
        out.push_str("}}");
        if out.len()>MAX_BYTES{return Err(FontError::TooLarge);}
        Ok(out)
    }
}
impl TTFLoader{
    /// Native local equivalent of the source TTFLoader conversion result,
    /// reusing existing SFNT/collection/WOFF1 outline decoder subsets.
    pub fn parse_typeface_json(&self,bytes:&[u8])->Result<String,FontError>{
        self.parse(bytes)?.to_typeface_json()
    }
}
