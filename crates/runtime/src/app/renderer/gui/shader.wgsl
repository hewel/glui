struct Shape {
    rect: vec4f,
    radii: vec4f,
    inverse: vec4f,
    shift: vec2f,
    clip: u32,
    kind: u32,
}
struct Instance {
    shape: Shape,
    bounds: vec4f,
    secondary: vec4f,
    radii: vec4f,
    params: vec4f,
    colors: array<vec4f, 4>,
}
@group(0) @binding(0) var<storage, read> views: array<vec4f>;
@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var linear: sampler;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;
@group(0) @binding(2) var<storage, read> clips: array<Shape>;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) index: u32,
    @location(1) @interpolate(flat) origin: vec2f,
}
@vertex fn vs(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> Vertex {
    let corners = array(vec2f(0,0), vec2f(1,0), vec2f(0,1), vec2f(0,1), vec2f(1,0), vec2f(1,1));
    let bounds = instances[i].bounds;
    let view = views[v / 6u];
    let p = (mix(bounds.xy, bounds.zw, corners[v % 6u]) - view.xy) / view.zw;
    return Vertex(vec4f(p * vec2f(2,-2) + vec2f(-1,1), 0, 1), i, view.xy);
}

fn local(s: Shape, pixel: vec2f) -> vec2f {
    return s.inverse.xy * pixel.x + s.inverse.zw * pixel.y + s.shift;
}

// Project a physical pixel onto the local edge normal. Integrating the two
// uniform axes gives a trapezoidal kernel (a linear ramp on aligned edges).
fn coverage(d: f32, n: vec2f, m: vec4f) -> f32 {
    let w = abs(vec2f(dot(n,m.xy), dot(n,m.zw)));
    let hi = max(max(w.x,w.y), 1e-8);
    let lo = min(w.x,w.y);
    let x = max(0., (hi+lo)*0.5 - abs(d));
    let tail = select((x-lo*0.5)/hi, x*x/(2.*hi*max(lo,1e-8)), x < lo);
    return select(1.-tail, tail, d >= 0.);
}

fn box(p: vec2f, r: vec4f, radii: vec4f, m: vec4f) -> f32 {
    if any(r.zw <= r.xy) { return 0.; }
    let v = p - (r.xy+r.zw)*0.5;
    let radius = select(select(radii.x, radii.y, v.x>0.), select(radii.w, radii.z, v.x>0.), v.y>0.);
    let q = abs(v) - (r.zw-r.xy)*0.5 + radius;
    if radius > 0. && all(q > vec2f(0.)) {
        let len = length(q);
        return coverage(len-radius, sign(v)*q/len, m);
    }
    // Integrate opposing edges separately, including subpixel rules.
    let nx = vec2f(1,0);
    let ny = vec2f(0,1);
    let x = coverage(r.x-p.x,nx,m) - coverage(r.z-p.x,nx,m);
    let y = coverage(r.y-p.y,ny,m) - coverage(r.w-p.y,ny,m);
    return x*y;
}

// Each sector runs from an outer corner through the corresponding inner
// corner, then to the center. Inside the hole's bounding box the second
// segment partitions the remaining rounded arcs.
fn border(i: Instance, p: vec2f) -> vec4f {
    let r = i.shape.rect;
    let hole = i.secondary;
    let valid = all(hole.zw > hole.xy);
    let center = select(r.xy+r.zw,hole.xy+hole.zw,valid)*0.5;
    let right = p.x > center.x;
    let bottom = p.y > center.y;
    let side = vec2<bool>(right,bottom);
    let dir = select(vec2f(1),vec2f(-1),side);
    let outer = select(r.xy,r.zw,side);
    let inner = select(center,select(hole.xy,hole.zw,side),valid);
    let inside = all((p-inner)*dir >= vec2f(0.));
    let a = select(outer,inner,inside);
    let b = select(inner,center,inside);
    let v = (b-a)*dir;
    let n = vec2f(-v.y,v.x)*dir;
    let horizontal = select(0u,2u,bottom);
    let vertical = select(3u,1u,right);
    let weight = coverage(dot(p-a,n), n, i.shape.inverse);
    let h = select(vec4f(0),i.colors[horizontal],i.params[horizontal]>0.);
    let vert = select(vec4f(0),i.colors[vertical],i.params[vertical]>0.);
    return mix(vert,h,weight);
}

// Vello's erf7 approximation and rounded-box Gaussian (fine.wgsl and
// vello_common::encode). The argument is distance / std_dev, not / sqrt(2).
fn erf7(x: f32) -> f32 {
    let a = clamp(x,-10.,10.) * 1.128379167;
    let b = a*a;
    let t = a*(1.+b*(0.24295+b*(0.03395+0.0104*b)));
    return t*inverseSqrt(1.+t*t);
}
fn blurred(p: vec2f, rect: vec4f, params: vec4f, extent: vec4f) -> f32 {
    if any(rect.zw <= rect.xy) { return 0.; }
    let q = abs(p-(rect.xy+rect.zw)*0.5) - extent.xy + params.z;
    let v = max(q,vec2f(0.));
    let arc = pow(pow(v.x,params.w)+pow(v.y,params.w),1./params.w);
    let d = arc + min(0.,max(q.x,q.y)) - params.z;
    let scale = 0.5*erf7((max(extent.x,extent.y)-0.25*params.y)/params.x);
    return scale*(erf7((extent.z+d)/params.x)-erf7(d/params.x));
}

@fragment fn fs(v: Vertex) -> @location(0) vec4f {
    let i = instances[v.index];
    let s = i.shape;
    let pixel = v.position.xy + v.origin;
    let p = local(s,pixel);
    var alpha = box(p,s.rect,s.radii,s.inverse);
    var color = i.colors[0];
    switch s.kind {
        case 1u: {
            let t = saturate(0.5+dot(p-(s.rect.xy+s.rect.zw)*0.5,i.params.xy));
            // Same sample positions as vello_cpu's two-stop gradient LUT.
            let sample = mix(color,i.colors[1],floor(t*255.)/255.);
            color = floor(sample*255.+0.5)/255.;
        }
        case 2u, 3u: {
            alpha = max(0.,alpha-box(p,i.secondary,i.radii,s.inverse));
            if s.kind==3u { color = border(i,p); }
        }
        case 4u, 5u, 6u: {
            if s.kind==4u { alpha = 1.-alpha; }
            if s.kind==6u { alpha = 1.; }
            if alpha == 0. { return vec4f(0); }
            var shadow: f32;
            if i.params.x > 0. {
                shadow = blurred(p,i.secondary,i.params,i.radii);
            } else {
                shadow = box(p,i.secondary,i.radii,s.inverse);
            }
            alpha *= select(shadow,1.-shadow,s.kind==5u);
        }
        case 7u, 8u: {
            let uv = (p + i.params.xy) / vec2f(textureDimensions(source));
            let texel = textureSampleLevel(source, linear, uv, 0.);
            color *= select(texel, vec4f(texel.r), s.kind == 7u);
        }
        default: {}
    }
    var link = s.clip;
    while link != 0u {
        let c = clips[link-1u];
        alpha *= box(local(c,pixel),c.rect,c.radii,c.inverse);
        link = c.clip;
    }
    return color*alpha;
}
