//! Bounded original RFC 1950/1951 Zlib writer for local image chunks.
//! Uses fixed-code DEFLATE and bounded hash-chain LZ77; stored blocks when
//! compression is not smaller. No external codec or filesystem access.
use crate::{png::adler32,TextureError};
const MAX_INPUT:usize=32*1024*1024;
const WINDOW:usize=32_768;
const HASH_SIZE:usize=65_536;
const MAX_CANDIDATES:usize=32;
const MAX_SEARCH_WORK:usize=64_000_000;
const LB:[usize;29]=[3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LE:[u8;29]=[0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DB:[usize;30]=[1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DE:[u8;30]=[0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];
struct Bits{out:Vec<u8>,hold:u32,count:u8,limit:usize}
impl Bits{
    fn put(&mut self,value:u16,n:u8)->Option<()>{
        if n==0{return (value==0).then_some(());}
        if n>16||value as u32>=1u32<<n{return None;}
        self.hold|=(value as u32)<<self.count;self.count+=n;
        while self.count>=8{
            if self.out.len()>=self.limit{return None;}self.out.push(self.hold as u8);
            self.hold>>=8;self.count-=8;
        }Some(())
    }
    fn huffman(&mut self,code:u16,length:u8)->Option<()>{self.put(code.reverse_bits()>>(16-length),length)}
    fn literal(&mut self,symbol:usize)->Option<()>{
        let (code,length)=fixed_code(symbol)?;self.huffman(code,length)
    }
    fn finish(mut self)->Option<Vec<u8>>{
        if self.count!=0{if self.out.len()>=self.limit{return None;}self.out.push(self.hold as u8);}Some(self.out)
    }
}
fn fixed_code(symbol:usize)->Option<(u16,u8)>{
    Some(match symbol{0..=143=>(0x30+symbol as u16,8),144..=255=>(0x190+(symbol-144)as u16,9),256..=279=>((symbol-256)as u16,7),280..=287=>(0xc0+(symbol-280)as u16,8),_=>return None})
}
fn hash(data:&[u8],pos:usize)->Option<usize>{
    let b=data.get(pos..pos.checked_add(3)?)?;
    let value=(b[0]as u32)<<16|(b[1]as u32)<<8|b[2]as u32;
    Some((value.wrapping_mul(0x9e3779b1)>>16)as usize)
}
struct Dictionary{head:Vec<usize>,previous:Vec<usize>,work:usize}
impl Dictionary{
    fn new()->Self{Self{head:vec![usize::MAX;HASH_SIZE],previous:vec![usize::MAX;WINDOW],work:MAX_SEARCH_WORK}}
    fn insert(&mut self,data:&[u8],pos:usize){
        if let Some(h)=hash(data,pos){self.previous[pos&(WINDOW-1)]=self.head[h];self.head[h]=pos;}
    }
    fn best(&mut self,data:&[u8],pos:usize)->(usize,usize){
        let Some(h)=hash(data,pos)else{return (0,0);};let mut candidate=self.head[h];
        let max_len=(data.len()-pos).min(258);
        let(mut best,mut distance)=(0usize,0usize);
        for _ in 0..MAX_CANDIDATES{
            if self.work==0||candidate>=pos||pos-candidate>WINDOW{break;}
            let mut len=0;
            while len<max_len{
                if self.work==0{break;}self.work-=1;
                if data[candidate+len]!=data[pos+len]{break;}len+=1;
            }
            if len>best{best=len;distance=pos-candidate;if best==max_len{break;}}
            let older=self.previous[candidate&(WINDOW-1)];
            if older>=candidate{break;}candidate=older;
        }
        if best<3{(0,0)}else{(best,distance)}
    }
}
fn codes(length:usize,distance:usize)->Option<(usize,usize)>{
    let l=(0..LB.len()).rev().find(|&i|LB[i]<=length)?;
    let d=(0..DB.len()).rev().find(|&i|DB[i]<=distance)?;
    Some((l,d))
}
fn fixed(data:&[u8],limit:usize)->Option<Vec<u8>>{
    let mut w=Bits{out:Vec::new(),hold:0,count:0,limit};w.put(3,3)?;
    let mut dict=Dictionary::new();let mut pos=0;
    while pos<data.len(){
        let (length,distance)=dict.best(data,pos);
        let selected=if length>=3{
            let (l,d)=codes(length,distance)?;
            let cost=fixed_code(257+l)?.1 as usize+LE[l]as usize+5+DE[d]as usize;
            let literal_cost=data[pos..pos+length].iter().map(|&v|if v<=143{8usize}else{9usize}).sum::<usize>();
            if cost<literal_cost{Some((length,distance,l,d))}else{None}
        }else{None};
        let consumed=if let Some((length,distance,l,d))=selected{
            w.literal(257+l)?;w.put((length-LB[l])as u16,LE[l])?;
            w.huffman(d as u16,5)?;w.put((distance-DB[d])as u16,DE[d])?;length
        }else{w.literal(data[pos]as usize)?;1};
        for i in pos..pos+consumed{dict.insert(data,i);}
        pos+=consumed;
    }
    w.literal(256)?;w.finish()
}
fn stored(data:&[u8])->Vec<u8>{
    let blocks=data.len().div_ceil(65535).max(1);let mut out=Vec::with_capacity(data.len()+blocks*5);
    if data.is_empty(){out.extend_from_slice(&[1,0,0,255,255]);return out;}
    for (i,b) in data.chunks(65535).enumerate(){
        out.push(u8::from(i+1==blocks));let n=b.len()as u16;
        out.extend_from_slice(&n.to_le_bytes());out.extend_from_slice(&(!n).to_le_bytes());out.extend_from_slice(b);
    }out
}
/// Preserve exact bytes. The search budget is a bound on comparisons, not a
/// requirement to compress difficult input; once spent, emit literals/stored.
pub(crate) fn encode_zlib(data:&[u8])->Result<Vec<u8>,TextureError>{
    if data.len()>MAX_INPUT{return Err(TextureError::TooLarge);}
    let stored_len=data.len()+data.len().div_ceil(65535).max(1)*5;
    let deflate=fixed(data,stored_len).filter(|v|v.len()<stored_len).unwrap_or_else(||stored(data));
    let mut out=Vec::with_capacity(deflate.len()+6);out.extend_from_slice(&[0x78,0x01]);out.extend(deflate);
    out.extend_from_slice(&adler32(data).to_be_bytes());Ok(out)
}
