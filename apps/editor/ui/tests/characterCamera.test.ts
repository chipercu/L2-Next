import {test} from "node:test";
import assert from "node:assert/strict";
import {focusAt,frameCharacter,zoomCharacter} from "../src/characterCamera.ts";

test("wardrobe frames the front above the motion panel and between equipment slots",()=>{
  const full=frameCharacter(1350,900,64,124);
  assert.equal(full.yaw,Math.PI);
  const height=2.4/(2*Math.tan(Math.PI/8)*full.distance);
  assert.ok(height>0.8 && height<0.9);
  for(const [width,h] of [[1350,900],[840,760],[600,900]]){
    const v=frameCharacter(width,h,64,124);
    const span=2*Math.tan(Math.PI/8)*(v.distance-0.2);
    assert.ok(0.5-(1.2-v.focus!)/span>0);
    assert.ok(0.5+(1.2+v.focus!)/span<1-64/h);
    assert.ok(2.4*0.8/span*h<width-248);
  }
});
test("zoom towards the head, reverse and clamp vertical movement",()=>{
  const v=frameCharacter(1350,900,64,124);
  const near=zoomCharacter(v,1.5,0.1);
  assert.ok(near.focus>v.focus!);
  assert.ok(Math.abs(zoomCharacter(near,v.distance,0.1).focus-v.focus!)<1e-6);
  assert.equal(zoomCharacter(v,2,0.5).focus,v.focus);
  assert.equal(focusAt(v,100),1.2);
  assert.equal(focusAt(v,-100),-1.2);
});
