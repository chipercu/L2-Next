// Same vertical FOV as the preview camera. The inspector fits the largest axis to 2.4.
const span = 2 * Math.tan(Math.PI / 8);
export type OrbitView = {yaw:number;pitch:number;distance:number;focus?:number;frameHeight?:number};

export function frameCharacter(width:number,height:number,bottom:number,side:number):OrbitView {
  // Leave space for the clip controls, both equipment columns and some depth.
  const h = Math.max(height, 1);
  const reserved = Math.min(bottom / h, 0.4);
  const available = Math.max(0.2, (width - 2 * side) / h);
  const distance = 0.2 + 2.4 / (span * 0.94 * Math.min(1 - reserved, available / 0.8));
  return {yaw:Math.PI,pitch:0,distance,focus:Math.max(-1.2,-reserved * span * (distance - 0.2) / 2)};
}

// Keep the pointed height in view while zooming. At steep angles reduce the
// vertical correction because the camera is looking along the character axis.
export function focusAt(view:OrbitView, delta:number) {
  const height = (view.focus ?? 0) + delta * Math.cos(view.pitch) * span;
  return Math.max(-1.2, Math.min(1.2, height));
}

export function zoomCharacter(view:OrbitView, distance:number, cursorY:number) {
  const delta = (0.5 - cursorY) * (view.distance - distance);
  return {...view, distance, focus:focusAt(view,delta)};
}
