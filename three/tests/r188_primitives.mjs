import { registerHooks } from 'node:module';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

export async function cases(source) {
    const core = pathToFileURL(join(source, 'src/Three.js')).href;
    const T = await import(core);
    // Source-only checkouts do not have build/three.module.js. Resolve the
    // addon's bare 'three' import to the exact same pinned source instead.
    const addon = pathToFileURL(join(source, 'examples/jsm/geometries/RoundedBoxGeometry.js')).href;
    const hooks = registerHooks({
        resolve(specifier, context, next) {
            return next(context.parentURL === addon && specifier === 'three' ? core : specifier, context);
        },
    });
    let RoundedBoxGeometry;
    try {
        ({ RoundedBoxGeometry } = await import(addon));
    } finally {
        hooks.deregister();
    }
    const profile = [[0,-1], [0.8,-0.8], [1,0.4], [0.3,0.5], [0,1]].map(p => new T.Vector2(...p));
    return [
        ['box', new T.BoxGeometry(2, 3, 4)],
        ['box-grid', new T.BoxGeometry(1.5, 2, 3.5, 2, 3, 4)],
        ['plane', new T.PlaneGeometry(3, 2)],
        ['plane-grid', new T.PlaneGeometry(2, 3, 4, 3)],
        ['sphere', new T.SphereGeometry(1.5, 9, 6)],
        ['sphere-slice', new T.SphereGeometry(1, 7, 4, 0.3, 3.6, 0.4, 1.8)],
        ['circle', new T.CircleGeometry(1.5, 7)],
        ['circle-slice', new T.CircleGeometry(1.5, 8, -0.5, 2.5)],
        ['ring', new T.RingGeometry(0.25, 1.5, 9, 3)],
        ['ring-slice', new T.RingGeometry(0.5, 1.25, 7, 2, 0.25, 3.5)],
        ['cylinder', new T.CylinderGeometry(0.6, 1, 2, 8, 3, false)],
        ['cylinder-slice', new T.CylinderGeometry(0.9, 0.5, 2, 7, 3, false, 0.2, 4.5)],
        ['cylinder-open', new T.CylinderGeometry(0.8, 1, 2, 6, 2, true)],
        ['torus', new T.TorusGeometry(1.5, 0.4, 6, 11)],
        ['torus-slice', new T.TorusGeometry(1, 0.3, 5, 8, 3.5, 0.4, 2.1)],
        ['cone', new T.ConeGeometry(0.75, 2, 7, 3, false)],
        ['capsule', new T.CapsuleGeometry(0.4, 1.3, 3, 8, 1)],
        ['capsule-grid', new T.CapsuleGeometry(1, 2.5, 5, 9, 4)],
        ['capsule-zero-height', new T.CapsuleGeometry(0.75, 0, 3, 7, 2)],
        ['lathe', new T.LatheGeometry(profile, 9)],
        ['lathe-slice', new T.LatheGeometry(profile.slice(1, 4), 7, -0.5, 3.3)],
        ['rounded-box', new RoundedBoxGeometry(2, 1, 3, 3, 0.2)],
        ['rounded-box-clamp', new RoundedBoxGeometry(1, 2, 3, 2, 0.9)],
        ['rounded-box-zero-segments', new RoundedBoxGeometry(2, 3, 4, 0, 0.2)],
        ['tetrahedron', new T.TetrahedronGeometry(1.25, 0)],
        ['tetrahedron-grid', new T.TetrahedronGeometry(1.5, 3)],
        ['octahedron', new T.OctahedronGeometry(0.75, 2)],
        ['icosahedron', new T.IcosahedronGeometry(1.25, 2)],
        ['icosahedron-grid', new T.IcosahedronGeometry(1.25, 3)],
        ['dodecahedron', new T.DodecahedronGeometry(1.5, 0)],
        ['dodecahedron-grid', new T.DodecahedronGeometry(1.25, 3)],
        ['polyhedron', new T.PolyhedronGeometry(
            [1,1,1, -2,-1,1, -1,1,-1, 1,-1,-1], [2,1,0, 0,3,2, 1,3,0, 2,3,1], 1.5, 2)],
    ].map(([id, geometry]) => ({ id, geometry }));
}
