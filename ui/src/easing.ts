import bezier from "bezier-easing";

// Sample once, never from a frame callback. Older WebViews use ease-out.
export const entranceEase=bezier(.22,.78,.26,1);
const stops=Array.from({length:21},(_,i)=>entranceEase(i/20).toFixed(5));
const cssCurve="linear("+stops.join(",")+")";
if(CSS.supports("animation-timing-function",cssCurve)){
  document.documentElement.style.setProperty("--pd-entrance-ease",cssCurve);
}
