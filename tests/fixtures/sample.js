// hi
import fs from "fs";
class Foo extends Bar {
  method(a, b = 2) { return this.x?.y(a, `t ${b + 1}`) ?? null; }
}
const f = (x) => /ab+c/g.test(x) || undefined;
console.log(new Foo(), true, 0x1f);
function g(a, cb) { const n = a + 1; console.log(n, cb(a), a.length, outer); }
const q = html`<p class="x">${name}</p>`;
const s = css`.a { color: red; }`;
