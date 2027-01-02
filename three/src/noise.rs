//! Native gradient noise. Reference contracts: r188 ImprovedNoise and
//! SimplexNoise; algorithms independently expressed using fixed-size arrays.
//! The standard numerical permutation is from Ken Perlin's 2002 published
//! reference (https://cs.nyu.edu/~perlin/noise/).
use crate::MathError;

const STANDARD:[u8;256]=[151,160,137,91,90,15,131,13,201,95,96,53,194,233,7,225,140,36,103,30,69,142,8,99,37,240,21,10,23,190,6,148,247,120,234,75,0,26,197,62,94,252,219,203,117,35,11,32,57,177,33,88,237,149,56,87,174,20,125,136,171,168,68,175,74,165,71,134,139,48,27,166,77,146,158,231,83,111,229,122,60,211,133,230,220,105,92,41,55,46,245,40,244,102,143,54,65,25,63,161,1,216,80,73,209,76,132,187,208,89,18,169,200,196,135,130,116,188,159,86,164,100,109,198,173,186,3,64,52,217,226,250,124,123,5,202,38,147,118,126,255,82,85,212,207,206,59,227,47,16,58,17,182,189,28,42,223,183,170,213,119,248,152,2,44,154,163,70,221,153,101,155,167,43,172,9,129,22,39,253,19,98,108,110,79,113,224,232,178,185,112,104,218,246,97,228,251,34,242,193,238,210,144,12,191,179,162,241,81,51,145,235,249,14,239,107,49,192,214,31,181,199,106,157,184,84,204,176,115,121,50,45,127,4,150,254,138,236,205,93,222,114,67,29,24,72,243,141,128,195,78,66,215,61,156,180];

fn splitmix(state:&mut u64)->u64{
    *state=state.wrapping_add(0x9e3779b97f4a7c15);
    let mut x=*state;x=(x^(x>>30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x=(x^(x>>27)).wrapping_mul(0x94d049bb133111eb);x^(x>>31)
}
fn seeded(mut seed:u64)->[u8;256]{
    let mut p=std::array::from_fn(|i|i as u8);
    for i in (1..256).rev(){let n=(i+1) as u64;let threshold=n.wrapping_neg()%n;let r=loop{let r=splitmix(&mut seed);if r>=threshold{break r;}};p.swap(i,(r%n) as usize);}
    p
}
fn grad3(h:u8,p:[f64;3])->f64{
    let [x,y,z]=p;let h=h&15;let a=if h<8{x}else{y};let b=if h<4{y}else if h==12||h==14{x}else{z};
    (if h&1==0{a}else{-a})+(if h&2==0{b}else{-b})
}
fn valid<const N:usize>(p:[f64;N])->Result<(),MathError>{
    if p.iter().any(|v|!v.is_finite()){return Err(MathError::NonFinite);}
    // Limit lattice coordinates so skew, offsets and integer cells remain
    // representable; never silently saturate large coordinates.
    if p.iter().any(|v|v.abs()>1.0e12){return Err(MathError::InvalidParameter);}Ok(())
}
fn hash<const N:usize>(p:&[u8;256],cell:[i64;N])->u8{
    let mut h=0u8;for i in (0..N).rev(){h=p[(cell[i] as u8).wrapping_add(h) as usize];}h
}
fn fade(t:f64)->f64{t*t*t*(t*(t*6.0-15.0)+10.0)}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ImprovedNoise{table:[u8;256]}
impl Default for ImprovedNoise{fn default()->Self{Self::new()}}
impl ImprovedNoise{
    pub const fn new()->Self{Self{table:STANDARD}}
    pub fn with_seed(seed:u64)->Self{Self{table:seeded(seed)}}
    pub const fn from_table(table:[u8;256])->Self{Self{table}}
    pub fn noise(&self,x:f64,y:f64,z:f64)->Result<f64,MathError>{
        let p=[x,y,z];valid(p)?;let cell=p.map(|v|v.floor() as i64);let offset=std::array::from_fn::<_,3,_>(|i|p[i]-cell[i] as f64);let weights=offset.map(fade);
        // As in the standard Perlin gradient lattice, hash X then Y then Z.
        let mut result=0.0;for corner in 0..8{let delta:[i64;3]=std::array::from_fn(|i|((corner>>i)&1) as i64);
            let c:[i64;3]=std::array::from_fn(|i|cell[i]+delta[i]);let h=hash(&self.table,[c[2],c[1],c[0]]);
            let d=std::array::from_fn(|i|offset[i]-delta[i] as f64);
            let w=(0..3).map(|i|if delta[i]==0{1.0-weights[i]}else{weights[i]}).product::<f64>();
            result+=w*grad3(h,d);
        }Ok(result)
    }
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct SimplexNoise{table:[u8;256]}
impl Default for SimplexNoise{fn default()->Self{Self::new(0)}}
impl SimplexNoise{
    /// Deterministic shuffled permutation; unlike the JS default it does not
    /// depend on ambient random state.
    pub fn new(seed:u64)->Self{Self{table:seeded(seed)}}
    /// Explicit table accepts duplicate entries, as does upstream's random
    /// constructor. To reproduce its lattice, pass the same 256 entries.
    pub const fn from_table(table:[u8;256])->Self{Self{table}}
    pub fn with_random(mut random:impl FnMut()->f64)->Result<Self,MathError>{
        let mut table=[0;256];for x in &mut table{let r=random();if !(0.0..1.0).contains(&r){return Err(MathError::InvalidParameter);}*x=(r*256.0).floor() as u8;}Ok(Self::from_table(table))
    }
    pub fn noise(&self,x:f64,y:f64)->Result<f64,MathError>{self.evaluate([x,y],0.5,70.0)}
    pub fn noise3d(&self,x:f64,y:f64,z:f64)->Result<f64,MathError>{self.evaluate([x,y,z],0.6,32.0)}
    pub fn noise4d(&self,x:f64,y:f64,z:f64,w:f64)->Result<f64,MathError>{self.evaluate([x,y,z,w],0.6,27.0)}
    fn evaluate<const N:usize>(&self,p:[f64;N],radius:f64,scale:f64)->Result<f64,MathError>{
        valid(p)?;let root=((N+1) as f64).sqrt();let f=(root-1.0)/N as f64;let g=(1.0-1.0/root)/N as f64;
        let skew=p.iter().sum::<f64>()*f;let cell=p.map(|x|(x+skew).floor() as i64);
        let unskew=cell.iter().sum::<i64>() as f64*g;let d:[f64;N]=std::array::from_fn(|i|p[i]-cell[i] as f64+unskew);
        // Rank local coordinates to visit the N+1 simplex corners, without a
        // large hand-maintained 4D lookup table.
        let mut order:[usize;N]=std::array::from_fn(|i|i);order.sort_by(|&a,&b|d[b].total_cmp(&d[a]).then(b.cmp(&a)));
        let mut offset=[0i64;N];let mut total=0.0;
        for k in 0..=N{
            let c=std::array::from_fn(|i|cell[i]+offset[i]);
            let q:[f64;N]=std::array::from_fn(|i|d[i]-offset[i] as f64+k as f64*g);
            let falloff=radius-q.iter().map(|v|v*v).sum::<f64>();
            if falloff>0.0{
                let h=hash::<N>(&self.table,c);let mut grad=0.0;
                if N==4{let group=h as usize%32;let zero=group/8;let mut bit=0;for (i,&v) in q.iter().enumerate(){if i!=zero{grad+=if group&(4>>bit)==0{v}else{-v};bit+=1;}}}
                else{let group=h as usize%12;let axes=match group/4{0=>[0,1],1=>[0,2],_=>[1,2]};for (bit,i) in axes.into_iter().enumerate(){if i<N{grad+=if group&(1<<bit)==0{q[i]}else{-q[i]};}}}
                total+=falloff.powi(4)*grad;
            }if k<N{offset[order[k]]=1;}
        }Ok(total*scale)
    }
}
