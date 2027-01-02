//! CSS named colors are standardized RGB values. The keyword set is compared
//! against the pinned r188 Color.js. Parser is original Rust, limited to
//! hex, named colors, rgb/rgba and hsl/hsla; no dynamic CSS variables.
use crate::{Color,ColorManagement,ColorSpace,MathError};
impl Color{
    pub fn from_color_name(name:&str)->Result<Self,MathError>{
        let code=match name.trim().to_ascii_lowercase().as_str(){
            "aliceblue"=>0xf0f8ff,
            "antiquewhite"=>0xfaebd7,
            "aqua"=>0x00ffff,
            "aquamarine"=>0x7fffd4,
            "azure"=>0xf0ffff,
            "beige"=>0xf5f5dc,
            "bisque"=>0xffe4c4,
            "black"=>0x000000,
            "blanchedalmond"=>0xffebcd,
            "blue"=>0x0000ff,
            "blueviolet"=>0x8a2be2,
            "brown"=>0xa52a2a,
            "burlywood"=>0xdeb887,
            "cadetblue"=>0x5f9ea0,
            "chartreuse"=>0x7fff00,
            "chocolate"=>0xd2691e,
            "coral"=>0xff7f50,
            "cornflowerblue"=>0x6495ed,
            "cornsilk"=>0xfff8dc,
            "crimson"=>0xdc143c,
            "cyan"=>0x00ffff,
            "darkblue"=>0x00008b,
            "darkcyan"=>0x008b8b,
            "darkgoldenrod"=>0xb8860b,
            "darkgray"=>0xa9a9a9,
            "darkgreen"=>0x006400,
            "darkgrey"=>0xa9a9a9,
            "darkkhaki"=>0xbdb76b,
            "darkmagenta"=>0x8b008b,
            "darkolivegreen"=>0x556b2f,
            "darkorange"=>0xff8c00,
            "darkorchid"=>0x9932cc,
            "darkred"=>0x8b0000,
            "darksalmon"=>0xe9967a,
            "darkseagreen"=>0x8fbc8f,
            "darkslateblue"=>0x483d8b,
            "darkslategray"=>0x2f4f4f,
            "darkslategrey"=>0x2f4f4f,
            "darkturquoise"=>0x00ced1,
            "darkviolet"=>0x9400d3,
            "deeppink"=>0xff1493,
            "deepskyblue"=>0x00bfff,
            "dimgray"=>0x696969,
            "dimgrey"=>0x696969,
            "dodgerblue"=>0x1e90ff,
            "firebrick"=>0xb22222,
            "floralwhite"=>0xfffaf0,
            "forestgreen"=>0x228b22,
            "fuchsia"=>0xff00ff,
            "gainsboro"=>0xdcdcdc,
            "ghostwhite"=>0xf8f8ff,
            "gold"=>0xffd700,
            "goldenrod"=>0xdaa520,
            "gray"=>0x808080,
            "green"=>0x008000,
            "greenyellow"=>0xadff2f,
            "grey"=>0x808080,
            "honeydew"=>0xf0fff0,
            "hotpink"=>0xff69b4,
            "indianred"=>0xcd5c5c,
            "indigo"=>0x4b0082,
            "ivory"=>0xfffff0,
            "khaki"=>0xf0e68c,
            "lavender"=>0xe6e6fa,
            "lavenderblush"=>0xfff0f5,
            "lawngreen"=>0x7cfc00,
            "lemonchiffon"=>0xfffacd,
            "lightblue"=>0xadd8e6,
            "lightcoral"=>0xf08080,
            "lightcyan"=>0xe0ffff,
            "lightgoldenrodyellow"=>0xfafad2,
            "lightgray"=>0xd3d3d3,
            "lightgreen"=>0x90ee90,
            "lightgrey"=>0xd3d3d3,
            "lightpink"=>0xffb6c1,
            "lightsalmon"=>0xffa07a,
            "lightseagreen"=>0x20b2aa,
            "lightskyblue"=>0x87cefa,
            "lightslategray"=>0x778899,
            "lightslategrey"=>0x778899,
            "lightsteelblue"=>0xb0c4de,
            "lightyellow"=>0xffffe0,
            "lime"=>0x00ff00,
            "limegreen"=>0x32cd32,
            "linen"=>0xfaf0e6,
            "magenta"=>0xff00ff,
            "maroon"=>0x800000,
            "mediumaquamarine"=>0x66cdaa,
            "mediumblue"=>0x0000cd,
            "mediumorchid"=>0xba55d3,
            "mediumpurple"=>0x9370db,
            "mediumseagreen"=>0x3cb371,
            "mediumslateblue"=>0x7b68ee,
            "mediumspringgreen"=>0x00fa9a,
            "mediumturquoise"=>0x48d1cc,
            "mediumvioletred"=>0xc71585,
            "midnightblue"=>0x191970,
            "mintcream"=>0xf5fffa,
            "mistyrose"=>0xffe4e1,
            "moccasin"=>0xffe4b5,
            "navajowhite"=>0xffdead,
            "navy"=>0x000080,
            "oldlace"=>0xfdf5e6,
            "olive"=>0x808000,
            "olivedrab"=>0x6b8e23,
            "orange"=>0xffa500,
            "orangered"=>0xff4500,
            "orchid"=>0xda70d6,
            "palegoldenrod"=>0xeee8aa,
            "palegreen"=>0x98fb98,
            "paleturquoise"=>0xafeeee,
            "palevioletred"=>0xdb7093,
            "papayawhip"=>0xffefd5,
            "peachpuff"=>0xffdab9,
            "peru"=>0xcd853f,
            "pink"=>0xffc0cb,
            "plum"=>0xdda0dd,
            "powderblue"=>0xb0e0e6,
            "purple"=>0x800080,
            "rebeccapurple"=>0x663399,
            "red"=>0xff0000,
            "rosybrown"=>0xbc8f8f,
            "royalblue"=>0x4169e1,
            "saddlebrown"=>0x8b4513,
            "salmon"=>0xfa8072,
            "sandybrown"=>0xf4a460,
            "seagreen"=>0x2e8b57,
            "seashell"=>0xfff5ee,
            "sienna"=>0xa0522d,
            "silver"=>0xc0c0c0,
            "skyblue"=>0x87ceeb,
            "slateblue"=>0x6a5acd,
            "slategray"=>0x708090,
            "slategrey"=>0x708090,
            "snow"=>0xfffafa,
            "springgreen"=>0x00ff7f,
            "steelblue"=>0x4682b4,
            "tan"=>0xd2b48c,
            "teal"=>0x008080,
            "thistle"=>0xd8bfd8,
            "tomato"=>0xff6347,
            "turquoise"=>0x40e0d0,
            "violet"=>0xee82ee,
            "wheat"=>0xf5deb3,
            "white"=>0xffffff,
            "whitesmoke"=>0xf5f5f5,
            "yellow"=>0xffff00,
            "yellowgreen"=>0x9acd32,
            _=>return Err(MathError::InvalidParameter),
        };
        Ok(Self::hex(code))
    }
    pub fn set_color_name(&mut self,name:&str)->Result<&mut Self,MathError>{*self=Self::from_color_name(name)?;Ok(self)}
    pub fn from_style(value:&str)->Result<Self,MathError>{
        if value.len()>256{return Err(MathError::InvalidParameter);}
        let value=value.trim().to_ascii_lowercase();
        let value=value.as_str();
        if let Some(hex)=value.strip_prefix('#'){
            let n=u32::from_str_radix(hex,16).map_err(|_|MathError::InvalidParameter)?;
            return match hex.len(){
                3=>Ok(Self::hex(((n>>8)&0xf)*0x110000+((n>>4)&0xf)*0x1100+(n&0xf)*0x11)),
                6=>Ok(Self::hex(n)),
                4 if n&0xf==0xf=>{let n=n>>4;Ok(Self::hex(((n>>8)&0xf)*0x110000+((n>>4)&0xf)*0x1100+(n&0xf)*0x11))},
                8 if n&0xff==0xff=>Ok(Self::hex(n>>8)),
                4|8=>Err(MathError::UnsupportedFeature("nonopaque CSS color")),
                _=>Err(MathError::InvalidParameter),
            };
        }
        let Some((kind,rest))=value.split_once('(')else{return Self::from_color_name(value);};
        let inside=rest.strip_suffix(')').ok_or(MathError::InvalidParameter)?;
        let (body,alpha)=if let Some((body,alpha))=inside.split_once('/'){(body,Some(alpha.trim()))}else{(inside,None)};
        let mut components=body.split(|c:char|c==','||c.is_ascii_whitespace()).filter(|s|!s.is_empty()).collect::<Vec<_>>();
        let alpha=if components.len()==4&&alpha.is_none(){components.pop()}else{alpha};
        if components.len()!=3{return Err(MathError::InvalidParameter);}
        let parse=|s:&str|->Result<f32,MathError>{let v=s.parse::<f32>().map_err(|_|MathError::InvalidParameter)?;if !v.is_finite(){return Err(MathError::InvalidParameter);}Ok(v)};
        let percentage=|s:&str|->Result<f32,MathError>{let p=s.strip_suffix('%').ok_or(MathError::InvalidParameter)?;Ok((parse(p)?/100.0).clamp(0.0,1.0))};
        if let Some(a)=alpha{let n=if a.ends_with('%'){percentage(a)?}else{parse(a)?.clamp(0.0,1.0)};if n<1.0{return Err(MathError::UnsupportedFeature("nonopaque CSS color"));}}
        match kind.trim(){
            "rgb"|"rgba"=>{
                let component=|s:&str|if s.ends_with('%'){percentage(s)}else{Ok((parse(s)?/255.0).clamp(0.0,1.0))};
                Ok(Self::from_rgb(component(components[0])?,component(components[1])?,component(components[2])?,ColorSpace::Srgb))
            }
            "hsl"|"hsla"=>{
                let hue=components[0];let h=if let Some(v)=hue.strip_suffix("turn"){parse(v)?}else if let Some(v)=hue.strip_suffix("grad"){parse(v)?/400.0}else if let Some(v)=hue.strip_suffix("rad"){parse(v)?/std::f32::consts::TAU}else{parse(hue.strip_suffix("deg").unwrap_or(hue))?/360.0};
                Self::from_hsl(h,percentage(components[1])?,percentage(components[2])?,ColorSpace::Srgb)
            }
            _=>Err(MathError::UnsupportedFeature("CSS color function")),
        }
    }
    pub fn set_style(&mut self,value:&str)->Result<&mut Self,MathError>{*self=Self::from_style(value)?;Ok(self)}
    pub fn to_style(self)->String{let c=ColorManagement::convert(self,ColorSpace::LinearSrgb,ColorSpace::Srgb);let[r,g,b]=c.to_array().map(|v|(v.clamp(0.0,1.0)*255.0).round()as u32);format!("rgb({r}, {g}, {b})")}
    pub fn set_scalar(&mut self,s:f32)->&mut Self{*self=Self::linear(s,s,s);self}
    pub fn set_from_vector3(&mut self,v:crate::Vector3)->&mut Self{*self=Self::linear(v.x,v.y,v.z);self}
    pub fn apply_matrix3(&mut self,m:crate::Matrix3)->&mut Self{let v=m.transform_vector(crate::Vector3::new(self.r,self.g,self.b));self.set_from_vector3(v)}
}
