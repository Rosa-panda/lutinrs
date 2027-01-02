import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

export async function cases(source) {
  const load = file => import(pathToFileURL(resolve(source, 'src', file)));
  const { BufferGeometry } = await load('core/BufferGeometry.js');
  const { Float32BufferAttribute } = await load('core/BufferAttribute.js');
  const { Vector3 } = await load('math/Vector3.js');
  const { LineCurve3, CubicBezierCurve3, CatmullRomCurve3 } = await load('extras/curves/Curves.js');
  const { TubeGeometry } = await load('geometries/TubeGeometry.js');
  const { TorusKnotGeometry } = await load('geometries/TorusKnotGeometry.js');
  const v = (x, y, z) => new Vector3(x, y, z);
  const path = closed => new CatmullRomCurve3([
    v(1, 0, 0), v(2, 1, 2), v(-1, 3, 1), v(-2, 0, -1), v(0, -1, 1),
  ], closed);
  const f = path(true).computeFrenetFrames(27, true);
  const frames = new BufferGeometry();
  const positions = [], normals = [], uvs = [], indices = [];
  f.tangents.forEach((t, i) => {
    positions.push(0, 0, 0, ...f.normals[i].toArray(), ...f.binormals[i].toArray());
    normals.push(...t.toArray(), ...t.toArray(), ...t.toArray());
    uvs.push(0, 0, 1, 0, 0, 1);
    indices.push(3 * i, 3 * i + 1, 3 * i + 2);
  });
  frames.setAttribute('position', new Float32BufferAttribute(positions, 3));
  frames.setAttribute('normal', new Float32BufferAttribute(normals, 3));
  frames.setAttribute('uv', new Float32BufferAttribute(uvs, 2));
  frames.setIndex(indices);
  return [
    { id: 'frames-closed', geometry: frames },
    { id: 'tube-default', geometry: new TubeGeometry() },
    { id: 'tube-line', geometry: new TubeGeometry(new LineCurve3(v(0, 0, 0), v(1, 0, 0)), 3, 0.25, 4, false) },
    { id: 'tube-cubic', geometry: new TubeGeometry(new CubicBezierCurve3(
      v(-1, 0, 0), v(0, 2, 1), v(2, 1, -2), v(3, 0, 1)), 13, 0.25, 7, false) },
    { id: 'tube-catmull-open', geometry: new TubeGeometry(path(false), 19, 0.125, 6, false) },
    { id: 'tube-catmull-closed', geometry: new TubeGeometry(path(true), 27, 0.25, 9, true) },
    { id: 'torus-link', geometry: new TorusKnotGeometry(1, 0.25, 32, 5, 2, 4) },
    { id: 'torus-knot-default', geometry: new TorusKnotGeometry() },
    { id: 'torus-knot-3-5', geometry: new TorusKnotGeometry(2, 0.25, 37, 7, 3, 5) },
  ];
}
