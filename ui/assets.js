// Offline counterpart of host/NativeAssets.hpp. The enclosing scene saves,
// translates and restores the context around each layer.
window.MUDAsset = (n, ctx, invalidate, uniforms) => {
  'use strict';
  const {width: w, height: h} = n;
  function read(key, fallback = 0, low = -65536, high = 65536) {
    const slot = n[key + 'Slot'];
    const value = uniforms?.[slot];
    return Number.isFinite(value) ? Math.max(low, Math.min(high, value)) : Math.fround(n[key] ?? fallback);
  }
  function clip(alpha) {
    ctx.beginPath();
    ctx.rect(0, 0, w, h);
    ctx.clip();
    ctx.globalAlpha = alpha;
  }
  if (n.type === 'Image') {
    const image = document.createElement('img');
    image.onload = invalidate;
    image.src = 'data:image/png;base64,' + n.png;
    return () => {
      if (!image.naturalWidth) return;
      const zoom = read('scale', 1, 0, 32), alpha = read('opacity', 1, 0, 1);
      if (!zoom || !alpha) return;
      clip(alpha);
      const iw = image.naturalWidth, ih = image.naturalHeight;
      let sx = w / iw, sy = h / ih;
      if (n.fit !== 'stretch') sx = sy = n.fit === 'cover' ? Math.max(sx, sy) : Math.min(sx, sy);
      ctx.translate(w / 2 + read('offsetX'), h / 2 + read('offsetY'));
      ctx.rotate(read('rotate'));
      ctx.scale(zoom * sx, zoom * sy);
      ctx.drawImage(image, -iw / 2, -ih / 2);
    };
  }

  const bitmap = document.createElement('canvas');
  const g = bitmap.getContext('2d');
  const rgba = (n.color ?? '#ffffff').slice(1).match(/../g).map(x => parseInt(x, 16));
  const model = new Float32Array(n.vertices), indices = n.triangles;
  const view = new Float64Array(model.length), screen = new Float64Array(model.length);
  let previous, image, zBuffer;
  function render(pose) {
    const [dx, dy, angle, zoom, rx, ry, stretch, lens, lx, ly, lz, base] = pose;
    const lightLength = Math.hypot(lx, ly, lz) || 1;
    const cx = Math.cos(rx), sx = Math.sin(rx), cy = Math.cos(ry), sy = Math.sin(ry);
    const cz = Math.cos(angle), sz = Math.sin(angle);
    const p = lens / Math.max(1, stretch), radius = .5 * Math.min(w, h) * zoom;
    for (let i = 0; i < model.length; i += 3) {
      const x = model[i], y = model[i + 1], z = model[i + 2];
      const y1 = cx*y - sx*z*stretch, z1 = sx*y + cx*z*stretch;
      const x2 = cy*x + sy*z1;
      view[i] = cz*x2 + sz*y1;
      view[i + 1] = cz*y1 - sz*x2;
      view[i + 2] = cy*z1 - sy*x;
      const k = 1 / (1 - p * view[i + 2]);
      screen[i] = .5*w + dx + radius*k*view[i];
      screen[i + 1] = .5*h + dy - radius*k*view[i + 1];
      screen[i + 2] = k*view[i + 2];
    }

    // Keep supersampling and high-overdraw limits identical on both hosts.
    let work = 0;
    for (let f = 0; f < indices.length; f += 3) {
      const a = 3*indices[f], b = 3*indices[f + 1], c = 3*indices[f + 2];
      const width = Math.max(screen[a], screen[b], screen[c]) - Math.min(screen[a], screen[b], screen[c]);
      const height = Math.max(screen[a+1], screen[b+1], screen[c+1]) - Math.min(screen[a+1], screen[b+1], screen[c+1]);
      work += Math.min(w, width) * Math.min(h, height);
    }
    let density = Math.min(2, 2048 / Math.max(w, h), Math.sqrt(1048576 / (w*h)));
    while (work*density*density > 16777216) density *= .5;
    const cols = Math.max(1, Math.round(w*density)), rows = Math.max(1, Math.round(h*density));
    if (!image || bitmap.width !== cols || bitmap.height !== rows) {
      bitmap.width = cols;
      bitmap.height = rows;
      image = g.createImageData(cols, rows);
      zBuffer = new Float32Array(cols * rows);
    } else image.data.fill(0);
    zBuffer.fill(-1e9);
    for (let i = 0; i < screen.length; i += 3) {
      screen[i] *= cols / w;
      screen[i + 1] *= rows / h;
    }
    for (let f = 0; f < indices.length; f += 3) {
      const a = 3*indices[f], b = 3*indices[f + 1], c = 3*indices[f + 2];
      const ax = screen[a], ay = screen[a+1], az = screen[a+2];
      const ux = screen[b]-ax, uy = screen[b+1]-ay, uz = screen[b+2]-az;
      const vx = screen[c]-ax, vy = screen[c+1]-ay, vz = screen[c+2]-az;
      const area = ux*vy - uy*vx;
      if (Math.abs(area) < 1e-10) continue;
      // Geometric normals are computed before projection. The signed
      // projected area tells which side of a two-sided face is visible.
      const ex = view[b]-view[a], ey = view[b+1]-view[a+1], ez = view[b+2]-view[a+2];
      const fx = view[c]-view[a], fy = view[c+1]-view[a+1], fz = view[c+2]-view[a+2];
      const nx = ey*fz-ez*fy, ny = ez*fx-ex*fz, nz = ex*fy-ey*fx;
      const dot = (nx*lx + ny*ly + nz*lz) / ((Math.hypot(nx, ny, nz) || 1) * lightLength);
      const shade = base + (1 - base) * Math.max(0, Math.min(1, area < 0 ? dot : -dot));
      const red = Math.round(rgba[0]*shade), green = Math.round(rgba[1]*shade), blue = Math.round(rgba[2]*shade);
      const left = Math.max(0, Math.floor(Math.min(ax, screen[b], screen[c])));
      const top = Math.max(0, Math.floor(Math.min(ay, screen[b+1], screen[c+1])));
      const right = Math.min(cols, Math.ceil(Math.max(ax, screen[b], screen[c])));
      const bottom = Math.min(rows, Math.ceil(Math.max(ay, screen[b+1], screen[c+1])));
      for (let y = top; y < bottom; ++y) {
        for (let x = left; x < right; ++x) {
          const px = x+.5-ax, py = y+.5-ay;
          const s = (px*vy-py*vx)/area, t = (py*ux-px*uy)/area;
          if (s < -1e-9 || t < -1e-9 || s+t > 1.000000001) continue;
          const i = y*cols+x, z = Math.fround(az + s*uz + t*vz);
          if (z <= zBuffer[i]) continue;
          zBuffer[i] = z;
          image.data[4*i] = red;
          image.data[4*i+1] = green;
          image.data[4*i+2] = blue;
          image.data[4*i+3] = rgba[3] ?? 255;
        }
      }
    }
    g.putImageData(image, 0, 0);
  }
  return () => {
    const zoom = read('scale', 1, 0, 32), alpha = read('opacity', 1, 0, 1);
    if (!zoom || !alpha) return;
    clip(alpha);
    const pose = [read('offsetX'), read('offsetY'), read('rotate'), zoom, read('rotateX'), read('rotateY'),
      read('depth', 1, 0, 8), read('perspective', .32, 0, .9),
      read('lightX', -.45), read('lightY', .7), read('lightZ', 1), read('ambient', .22, 0, 1)];
    if (!previous || pose.some((v, i) => v !== previous[i])) {
      render(pose);
      previous = pose;
    }
    ctx.drawImage(bitmap, 0, 0, w, h);
  };
};
