// Three.js r188 geometry source parity, synthetic inputs only.
// Node 24; the checkout must include src and examples/jsm/geometries.
// Usage: node three/tests/r188_parity.mjs --three-source /path/to/three.js
// Optional --rust-bin points at an already-built r188_parity example.
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const PIN = 'ef8cc6431ec0caea30aa9326dcf5d55d83f77391';
const args = process.argv.slice(2);
function arg(name) {
  const i = args.indexOf(name);
  if (i >= 0 && !args[i + 1]) throw new Error(`Missing ${name} value`);
  return i < 0 ? undefined : args[i + 1];
}
function run(command, argv, options = {}) {
  const result = spawnSync(command, argv, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, ...options });
  if (result.error || result.status !== 0) {
    throw new Error(`${command} failed: ${result.error || result.stderr || result.status}`);
  }
  return result.stdout;
}
const sourceArg = arg('--three-source');
if (!sourceArg) throw new Error('Provide --three-source with the pinned upstream source checkout');
const source = resolve(sourceArg);
if (run('git', ['-C', source, 'rev-parse', 'HEAD']).trim() !== PIN ||
    run('git', ['-C', source, 'status', '--porcelain', '--untracked-files=all', '--', 'src',
      'examples/jsm/geometries/RoundedBoxGeometry.js', 'package.json']).trim()) {
  throw new Error(`Expected pristine Three.js source at ${PIN}`);
}
const { ExtrudeGeometry } = await import(pathToFileURL(resolve(source, 'src/geometries/ExtrudeGeometry.js')));
const { Shape } = await import(pathToFileURL(resolve(source, 'src/extras/core/Shape.js')));
const { Path } = await import(pathToFileURL(resolve(source, 'src/extras/core/Path.js')));
const { Vector2 } = await import(pathToFileURL(resolve(source, 'src/math/Vector2.js')));

const square = [[0,0],[2,0],[2,2],[0,2]];
const triangle = [[0,0],[3,0],[0.2,1.4]];
const hole = [[0.5,0.5],[0.5,1.5],[1.5,1.5],[1.5,0.5]];
const defaults = { depth: 1, steps: 1, bevelEnabled: true, bevelSize: 0.1, bevelThickness: 0.2, bevelSegments: 3, bevelOffset: 0, curveSegments: 12 };
const concave = [[0,0],[3,0],[3,1],[1,1],[1,3],[0,3]];
const collinear = [[0,0],[1,0],[2,0],[2,2],[0,2]];
const cases = [
  ...await (await import('./r188_frames.mjs')).cases(source),
  ...await (await import('./r188_primitives.mjs')).cases(source),
  { id:'extrude-square-flat', rings:[square], opt:{...defaults,bevelEnabled:false} },
  { id:'extrude-square-default', rings:[square], opt:{...defaults} },
  { id:'extrude-square-offset', rings:[square], opt:{...defaults,bevelOffset:0.04,steps:2} },
  { id:'extrude-triangle-acute', rings:[triangle], opt:{...defaults} },
  { id:'extrude-hole-flat', rings:[square,hole], opt:{...defaults,bevelEnabled:false} },
  { id:'extrude-hole-beveled', rings:[square,hole], opt:{...defaults} },
  { id:'extrude-reversed-closed',rings:[[...square].reverse().concat([square[3]])],opt:{...defaults} },
  { id:'extrude-concave',rings:[concave],opt:{...defaults} },
  { id:'extrude-collinear',rings:[collinear],opt:{...defaults,bevelEnabled:false} },
  { id:'extrude-zero-bevel-segments',rings:[square],opt:{...defaults,bevelSegments:0} },
].filter(c => !arg('--case') || c.id === arg('--case'));
if (!cases.length) throw new Error('Unknown --case');
const line = c => c.geometry ? c.id : [c.id,c.opt.depth,c.opt.steps,c.opt.bevelEnabled,c.opt.bevelSize,c.opt.bevelThickness,c.opt.bevelSegments,c.opt.bevelOffset,
  c.rings.map(r => r.map(p => p.join(',')).join(';')).join('|')].join('\t');
const input = cases.map(line).join('\n')+'\n';
const binary = arg('--rust-bin');
const manifest = fileURLToPath(new URL('../Cargo.toml',import.meta.url));
const rust = binary
  ? run(resolve(binary), [], { input })
  : run('cargo',['run','--quiet','--offline','--manifest-path',manifest,'--example','r188_parity'],{ input });
const actual = new Map(rust.trim().split('\n').filter(Boolean).map(l => {const d=JSON.parse(l);return [d.id,d];}));

function reference(c) {
  let g = c.geometry;
  if (!g) {
    const shape = new Shape(c.rings[0].map(p=>new Vector2(...p)));
    shape.holes = c.rings.slice(1).map(r=>new Path(r.map(p=>new Vector2(...p))));
    g = new ExtrudeGeometry(shape,c.id==='extrude-square-default'?{}:c.opt);
  }
  return Object.fromEntries(['position','normal','uv'].map(k=>[k,Array.from(g.getAttribute(k).array)]).concat([['index',g.index?Array.from(g.index.array):null]]));
}
function compare(a,b,tolerance=0) {
  if (a === null || b === null) return { actualLength:a?.length??null, expectedLength:b?.length??null, mismatchCount:a===b?0:1, maxAbsDiff:null, firstMismatch:a===b?null:{indexType:[a===null?'non-indexed':'indexed',b===null?'non-indexed':'indexed']} };
  const n=Math.min(a.length,b.length);
  let mismatchCount=Math.abs(a.length-b.length),maxAbsDiff=0,firstMismatch=null;
  for(let i=0;i<n;i++) {
    const d=Math.abs(a[i]-b[i]); maxAbsDiff=Math.max(maxAbsDiff,d);
    if(d>tolerance){mismatchCount++;firstMismatch??={index:i,actual:a[i],expected:b[i]};}
  }
  if(a.length!==b.length)firstMismatch??={index:n,actual:a[n]??null,expected:b[n]??null};
  return {actualLength:a.length,expectedLength:b.length,mismatchCount,maxAbsDiff,firstMismatch};
}
function expanded(g, name, lanes) {
  const a=g[name];
  return g.index===null?a:g.index.flatMap(i=>a.slice(i*lanes,i*lanes+lanes));
}
function bounds(g) {
  let min=[Infinity,Infinity,Infinity],max=[-Infinity,-Infinity,-Infinity];
  for(let i=0;i<g.position.length;i++) {
    const axis=i%3; min[axis]=Math.min(min[axis],g.position[i]);max[axis]=Math.max(max[axis],g.position[i]);
  }
  return {min,max};
}
const totals={ passed:0, failed:0 };
for(const c of cases) {
  const a=actual.get(c.id),b=reference(c);
  if(!a||a.error) {
    totals.failed++;console.log(JSON.stringify({case:c.id,strictPass:false,error:a?.error??'missing Rust result'}));continue;
  }
  // Absolute tolerance reflects Rust f32 versus upstream Float32Array values.
  // Order and index representation are strict; no canonicalization is applied.
  const tolerance={position:1e-5,normal:1e-5,uv:1e-5,index:0};
  const strict=Object.fromEntries(['position','normal','uv','index'].map(k=>[k,compare(a[k],b[k],tolerance[k])]));
  const strictPass=Object.values(strict).every(x=>x.mismatchCount===0);
  const triangleOrder=Object.fromEntries([['position',3],['normal',3],['uv',2]].map(([k,l])=>[k,compare(expanded(a,k,l),expanded(b,k,l),tolerance[k])]));
  totals[strictPass?'passed':'failed']++;
  console.log(JSON.stringify({case:c.id,strictPass,strict,diagnosticOnly:{triangleOrder,bounds:{actual:bounds(a),expected:bounds(b)}}}));
}
console.log(JSON.stringify({pin:PIN,totals}));
process.exitCode=totals.failed?1:0;
