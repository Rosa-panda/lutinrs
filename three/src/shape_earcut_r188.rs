//! Ear order and left-hand hole bridging for validated planar contours.
//!
//! References: Three.js r188 src/extras/ShapeUtils.js and its Earcut 3.0.2
//! (https://github.com/mapbox/earcut/tree/v3.0.2). This is an index-arena
//! implementation of the ordinary simple-polygon path, not a vendored
//! JavaScript runtime. Self-intersecting contours are rejected by the caller.
//!
//! ISC License
//! Copyright (c) 2024, Mapbox
//! Permission to use, copy, modify, and/or distribute this software for any purpose
//! with or without fee is hereby granted, provided that the above copyright notice
//! and this permission notice appear in all copies.
//! THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
//! REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND
//! FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
//! INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS
//! OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER
//! TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
//! THIS SOFTWARE.

use crate::GeometryError;

type Point = [f64; 2];
#[derive(Clone, Copy)]
struct Link {
    index: usize,
    p: Point,
    prev: usize,
    next: usize,
}
struct RingArena { nodes: Vec<Link> }

fn area(a: Point, b: Point, c: Point) -> f64 {
    (b[1]-a[1])*(c[0]-b[0]) - (b[0]-a[0])*(c[1]-b[1])
}
fn point_in_triangle(a: Point, b: Point, c: Point, p: Point) -> bool {
    (c[0]-p[0])*(a[1]-p[1]) >= (a[0]-p[0])*(c[1]-p[1])
        && (a[0]-p[0])*(b[1]-p[1]) >= (b[0]-p[0])*(a[1]-p[1])
        && (b[0]-p[0])*(c[1]-p[1]) >= (c[0]-p[0])*(b[1]-p[1])
}
fn signed_area(points: &[Point]) -> f64 {
    let mut sum = 0.;
    let mut last = points[points.len()-1];
    for &p in points {
        sum += (last[0]-p[0])*(p[1]+last[1]);
        last=p;
    }
    sum
}

impl RingArena {
    fn push(&mut self, index: usize, p: Point) -> usize {
        let at=self.nodes.len();
        self.nodes.push(Link { index,p,prev:at,next:at });
        at
    }
    fn insert_after(&mut self, last:usize, at:usize) {
        let next=self.nodes[last].next;
        self.nodes[at].prev=last;
        self.nodes[at].next=next;
        self.nodes[last].next=at;
        self.nodes[next].prev=at;
    }
    fn remove(&mut self, at:usize) {
        let n=self.nodes[at];
        self.nodes[n.prev].next=n.next;
        self.nodes[n.next].prev=n.prev;
    }
    fn list(&mut self, points:&[Point], start:usize, end:usize, positive:bool)->usize {
        let forward=positive==(signed_area(&points[start..end])>0.);
        let mut last=None;
        for k in start..end {
            let i=if forward{k}else{end-1-(k-start)};
            let at=self.push(i,points[i]);
            if let Some(prev)=last { self.insert_after(prev,at); }
            last=Some(at);
        }
        let mut at=last.expect("validated nonempty ring");
        let next=self.nodes[at].next;
        if self.nodes[at].p==self.nodes[next].p {
            self.remove(at);
            at=next;
        }
        at
    }
    fn vertex_area(&self,a:usize,b:usize,c:usize)->f64 {
        area(self.nodes[a].p,self.nodes[b].p,self.nodes[c].p)
    }
    fn locally_inside(&self,a:usize,b:usize)->bool {
        let n=self.nodes[a];
        if self.vertex_area(n.prev,a,n.next)<0. {
            self.vertex_area(a,b,n.next)>=0. && self.vertex_area(a,n.prev,b)>=0.
        } else {
            self.vertex_area(a,b,n.prev)<0. || self.vertex_area(a,n.next,b)<0.
        }
    }
    fn filter(&mut self,start:usize, mut end:usize)->usize {
        let mut p=start;
        loop {
            let n=self.nodes[p];
            let remove=n.p==self.nodes[n.next].p || self.vertex_area(n.prev,p,n.next)==0.;
            if remove {
                self.remove(p);
                p=n.prev;
                end=p;
                if self.nodes[p].next==p {break;}
            } else {
                p=n.next;
                if p==end {break;}
            }
        }
        end
    }
    fn leftmost(&self,start:usize)->usize {
        let mut p=start;
        let mut best=start;
        loop {
            let a=self.nodes[p].p;
            let b=self.nodes[best].p;
            if a[0]<b[0] || (a[0]==b[0] && a[1]<b[1]) {best=p;}
            p=self.nodes[p].next;
            if p==start {return best;}
        }
    }
    fn sector_contains(&self,m:usize,p:usize)->bool {
        self.vertex_area(self.nodes[m].prev,m,self.nodes[p].prev)<0.
            && self.vertex_area(self.nodes[p].next,m,self.nodes[m].next)<0.
    }
    fn bridge(&self,hole:usize,outer:usize)->Option<usize> {
        let [hx,hy]=self.nodes[hole].p;
        let mut p=outer;
        let mut qx=f64::NEG_INFINITY;
        let mut m=None;
        if self.nodes[outer].p==[hx,hy] {return Some(outer);}
        loop {
            let a=self.nodes[p];
            let b=self.nodes[a.next];
            if b.p==[hx,hy] {return Some(a.next);}
            if hy<=a.p[1] && hy>=b.p[1] && a.p[1]!=b.p[1] {
                let x=a.p[0]+(hy-a.p[1])*(b.p[0]-a.p[0])/(b.p[1]-a.p[1]);
                if x<=hx && x>qx {
                    qx=x;
                    m=Some(if a.p[0]<b.p[0] {p}else{a.next});
                    if x==hx {return m;}
                }
            }
            p=a.next;
            if p==outer {break;}
        }
        let mut m=m?;
        let stop=m;
        let [mx,my]=self.nodes[m].p;
        let (a,c)=if hy<my {([hx,hy],[qx,hy])}else{([qx,hy],[hx,hy])};
        let b=[mx,my];
        let mut tan_min=f64::INFINITY;
        p=stop;
        loop {
            let [px,py]=self.nodes[p].p;
            if hx>=px && px>=mx && hx!=px && point_in_triangle(a,b,c,[px,py]) {
                let tan=(hy-py).abs()/(hx-px);
                let mx_now=self.nodes[m].p[0];
                if self.locally_inside(p,hole) && (tan<tan_min || (tan==tan_min && (px>mx_now || (px==mx_now && self.sector_contains(m,p))))) {
                    m=p; tan_min=tan;
                }
            }
            p=self.nodes[p].next;
            if p==stop {return Some(m);}
        }
    }
    fn split(&mut self,a:usize,b:usize)->usize {
        let aa=self.nodes[a];
        let bb=self.nodes[b];
        let a2=self.push(aa.index,aa.p);
        let b2=self.push(bb.index,bb.p);
        self.nodes[a].next=b;
        self.nodes[b].prev=a;
        self.nodes[a2].next=aa.next;
        self.nodes[aa.next].prev=a2;
        self.nodes[b2].next=a2;
        self.nodes[a2].prev=b2;
        self.nodes[bb.prev].next=b2;
        self.nodes[b2].prev=bb.prev;
        b2
    }
    fn ear(&self,at:usize)->bool {
        let n=self.nodes[at];
        let a=self.nodes[n.prev].p;
        let b=n.p;
        let c=self.nodes[n.next].p;
        if area(a,b,c)>=0. {return false;}
        let mut p=self.nodes[n.next].next;
        while p!=n.prev {
            let q=self.nodes[p];
            if q.p!=a && point_in_triangle(a,b,c,q.p) && self.vertex_area(q.prev,p,q.next)>=0. {return false;}
            p=q.next;
        }
        true
    }
    fn slice(&mut self, mut at:usize, faces:&mut Vec<[usize;3]>)->Result<(),GeometryError> {
        let mut stop=at;
        let mut filtered=false;
        while self.nodes[at].prev!=self.nodes[at].next {
            let n=self.nodes[at];
            if self.ear(at) {
                faces.push([self.nodes[n.prev].index,n.index,self.nodes[n.next].index]);
                self.remove(at);
                at=self.nodes[n.next].next;
                stop=at;
                continue;
            }
            at=n.next;
            if at==stop {
                if filtered {return Err(GeometryError::InvalidParameter);}
                at=self.filter(at,at);
                stop=at;
                filtered=true;
            }
        }
        Ok(())
    }
}

pub(super) fn triangulate(points:&[Point],starts:&[usize])->Result<Vec<[usize;3]>,GeometryError>{
    if starts.first()!=Some(&0) || points.len()<3 || points.len()>4096 {return Err(GeometryError::InvalidParameter);}
    let mut arena=RingArena { nodes:Vec::with_capacity(points.len()+2*starts.len()) };
    let mut outer=arena.list(points,0,*starts.get(1).unwrap_or(&points.len()),true);
    let mut holes=Vec::new();
    for i in 1..starts.len() {
        let start=starts[i];
        let end=*starts.get(i+1).unwrap_or(&points.len());
        if end-start<3 {return Err(GeometryError::InvalidParameter);}
        let ring=arena.list(points,start,end,false);
        holes.push(arena.leftmost(ring));
    }
    holes.sort_by(|&a,&b|{
        let p=arena.nodes[a].p;
        let q=arena.nodes[b].p;
        p[0].partial_cmp(&q[0]).unwrap_or(std::cmp::Ordering::Equal)
            .then_with(||p[1].partial_cmp(&q[1]).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(||{
                let ap=arena.nodes[arena.nodes[a].next].p;
                let bp=arena.nodes[arena.nodes[b].next].p;
                ((ap[1]-p[1])/(ap[0]-p[0])).partial_cmp(&((bp[1]-q[1])/(bp[0]-q[0]))).unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    for hole in holes {
        let bridge=arena.bridge(hole,outer).ok_or(GeometryError::InvalidParameter)?;
        let reverse=arena.split(bridge,hole);
        arena.filter(reverse,arena.nodes[reverse].next);
        outer=arena.filter(bridge,arena.nodes[bridge].next);
    }
    let mut faces=Vec::new();
    arena.slice(outer,&mut faces)?;
    if faces.is_empty(){return Err(GeometryError::InvalidParameter);}
    Ok(faces)
}
