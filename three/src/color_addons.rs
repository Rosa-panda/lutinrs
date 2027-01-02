//! Native HSV conversion and scalar colormap lookup, no browser canvas.
use crate::{Color,ColorManagement,ColorSpace,MathError};

pub struct ColorConverter;
impl ColorConverter{
    pub fn set_hsv(color:&mut Color,h:f32,s:f32,v:f32)->Result<&mut Color,MathError>{
        if [h,s,v].iter().any(|x|!x.is_finite()){return Err(MathError::NonFinite);}
        let h=h.rem_euclid(1.0)*6.0;let v=v.clamp(0.0,1.0);let c=v*s.clamp(0.0,1.0);
        let x=c*(1.0-(h.rem_euclid(2.0)-1.0).abs());let m=v-c;
        let [r,g,b]=match h.floor() as u32{0=>[c,x,0.0],1=>[x,c,0.0],2=>[0.0,c,x],3=>[0.0,x,c],4=>[x,0.0,c],_=>[c,0.0,x]};
        *color=Color::linear(r+m,g+m,b+m);Ok(color)
    }
    pub fn get_hsv(color:Color)->Result<[f32;3],MathError>{
        let [r,g,b]=color.to_array();if [r,g,b].iter().any(|x|!(0.0..=1.0).contains(x)){return Err(MathError::InvalidParameter);}
        let max=r.max(g).max(b);let min=r.min(g).min(b);let d=max-min;if d==0.0{return Ok([0.0,0.0,max]);}
        let h=if max==r{(g-b)/d}else if max==g{(b-r)/d+2.0}else{(r-g)/d+4.0};
        Ok([(h/6.0).rem_euclid(1.0),d/max,max])
    }
}

#[derive(Clone,Copy,Debug,PartialEq)]
pub struct ColorMapStop{pub position:f32,pub color:Color}
impl ColorMapStop{
    /// Palette constants are linear RGB, matching Three r188 LUT semantics.
    pub fn linear_hex(position:f32,hex:u32)->Self{Self{position,color:Color::linear(((hex>>16)&255) as f32/255.0,((hex>>8)&255) as f32/255.0,(hex&255) as f32/255.0)}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ColorMapKeyword{Rainbow,CoolToWarm,Blackbody,Grayscale}
impl ColorMapKeyword{
    pub fn stops(self)->Vec<ColorMapStop>{
        let values=match self{Self::Rainbow=>[0x0000ff,0x00ffff,0x00ff00,0xffff00,0xff0000],Self::CoolToWarm=>[0x3c4ec2,0x9bbcff,0xdcdcdc,0xf6a385,0xb40426],Self::Blackbody=>[0x000000,0x780000,0xe63200,0xffff00,0xffffff],Self::Grayscale=>[0x000000,0x404040,0x7f7f80,0xbfbfbf,0xffffff]};
        [0.0,0.2,0.5,0.8,1.0].into_iter().zip(values).map(|(p,c)|ColorMapStop::linear_hex(p,c)).collect()
    }
}
#[derive(Clone,Debug,PartialEq)]
pub struct Lut{stops:Vec<ColorMapStop>,colors:Vec<Color>,min:f32,max:f32}
impl Lut{
    pub fn new(map:ColorMapKeyword,count:usize)->Result<Self,MathError>{Self::from_stops(map.stops(),count)}
    /// Sample 0..=1 in count uniform intervals (count+1 colors).
    pub fn from_stops(stops:Vec<ColorMapStop>,count:usize)->Result<Self,MathError>{
        if !(1..=1_000_000).contains(&count)||!(2..=65_536).contains(&stops.len())||stops.first().is_none_or(|s|s.position!=0.0)||stops.last().is_none_or(|s|s.position!=1.0)||stops.iter().any(|s|!s.position.is_finite()||!s.color.is_finite())||stops.windows(2).any(|s|s[1].position<=s[0].position){return Err(MathError::InvalidParameter);}
        let mut colors=Vec::with_capacity(count+1);let mut j=0;for i in 0..=count{let t=i as f32/count as f32;while j+1<stops.len()-1&&t>stops[j+1].position{j+=1;}
            let a=stops[j];let b=stops[j+1];let w=(t-a.position)/(b.position-a.position);let mut c=a.color;c.lerp(b.color,w);
            if !c.is_finite(){return Err(MathError::NonFinite);}colors.push(c);
        }Ok(Self{stops,colors,min:0.0,max:1.0})
    }
    pub fn set_color_map(&mut self,map:ColorMapKeyword,count:usize)->Result<&mut Self,MathError>{self.set_stops(map.stops(),count)}
    pub fn set_stops(&mut self,stops:Vec<ColorMapStop>,count:usize)->Result<&mut Self,MathError>{let mut next=Self::from_stops(stops,count)?;next.min=self.min;next.max=self.max;*self=next;Ok(self)}
    pub fn copy(&mut self,lut:&Self)->&mut Self{self.clone_from(lut);self}
    pub fn set_range(&mut self,min:f32,max:f32)->Result<&mut Self,MathError>{if !min.is_finite()||!max.is_finite()||min>=max{return Err(MathError::InvalidParameter);}self.min=min;self.max=max;Ok(self)}
    pub fn set_min(&mut self,min:f32)->Result<&mut Self,MathError>{self.set_range(min,self.max)}
    pub fn set_max(&mut self,max:f32)->Result<&mut Self,MathError>{self.set_range(self.min,max)}
    pub fn stops(&self)->&[ColorMapStop]{&self.stops}
    pub fn colors(&self)->&[Color]{&self.colors}
    pub fn get_color(&self,value:f32)->Result<Color,MathError>{
        if !value.is_finite(){return Err(MathError::NonFinite);}
        let t=(f64::from(value.clamp(self.min,self.max))-f64::from(self.min))/(f64::from(self.max)-f64::from(self.min));
        Ok(self.colors[(t*(self.colors.len()-1) as f64).round() as usize])
    }
    /// Native RGBA8 replacement for a canvas strip. Top = high value.
    /// Specify storage/output color space explicitly rather than implying DOM.
    pub fn rgba8_strip(&self,space:ColorSpace)->Vec<u8>{
        let mut bytes=Vec::with_capacity(self.colors.len()*4);
        for &c in self.colors.iter().rev(){let c=ColorManagement::convert(c,ColorSpace::LinearSrgb,space);bytes.extend(c.to_array().map(|v|(v.clamp(0.0,1.0)*255.0).round() as u8));bytes.push(255);}bytes
    }
}

/// Static r188 addons/utils/ColorUtils.js color-temperature approximation.
/// Tanner Helland (2012), https://tannerhelland.com/2012/09/18/convert-temperature-rgb-algorithm-code.html.
/// Produces linear-sRGB native Color from approximate encoded sRGB; this
/// is not a spectral renderer or measured blackbody colorimetric model.
pub struct ColorUtils;
impl ColorUtils{
    pub fn from_kelvin(kelvin:f32)->Result<Color,MathError>{
        if !kelvin.is_finite(){return Err(MathError::NonFinite);}
        let temp=f64::from(kelvin.clamp(1000.0,40000.0))/100.0;
        let (r,g)=if temp<=66.0{
            (255.0,99.4708025861*temp.ln()-161.1195681661)
        }else{
            let t=temp-60.0;
            (329.698727446*t.powf(-0.1332047592),288.1221695283*t.powf(-0.0755148492))
        };
        let b=if temp>=66.0{255.0}else if temp<=19.0{0.0}else{
            138.5177312231*(temp-10.0).ln()-305.0447927307
        };
        let [r,g,b]=[r,g,b].map(|c|(c.clamp(0.0,255.0)/255.0) as f32);
        Ok(Color::from_rgb(r,g,b,ColorSpace::Srgb))
    }
    #[doc(alias="setKelvin")]
    pub fn set_kelvin(color:&mut Color,kelvin:f32)->Result<&mut Color,MathError>{
        *color=Self::from_kelvin(kelvin)?;Ok(color)
    }
}
