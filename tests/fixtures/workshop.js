const buttons=Object.fromEntries([...document.querySelectorAll('button')].map(b=>[b.textContent,b]));
const click=(key)=>buttons[key].click();
const initial=Wave.capture();
const must=(ok)=>{if(!ok) throw new Error(JSON.stringify(Wave.capture()))};
let count=0;
const off=Wave.subscribe(()=>++count);
click("Flutter");must(count===2 && Wave.values.drive===14);
click("B");must(Wave.values.drive===initial.drive);
click("Pulse");click("A");must(Wave.values.drive===14);
click("B");must(Wave.values.drive===2 && Wave.values.route===0);
click("Undo");must(Wave.values.drive===14);click("Redo");must(Wave.values.drive===2);
off();
const bank = WavePresets();
bank.save("Mix", ["mix"]);
const saved = JSON.stringify(bank);
Wave.set("mix", .1);
Wave.set("drive", 5);
WavePresets(JSON.parse(saved)).load("Mix");
must(Wave.values.mix === 1 && Wave.values.drive === 5);

const options = {ids:["drive"], key:"test"};
const first = WaveCompare(options);
Wave.set("drive", 2);
first.swap();
must(Wave.values.drive === 5);
first.dispose();
const second = WaveCompare(options);
must(second.active === "B");
second.swap();
must(Wave.values.drive === 2);
second.dispose();

let rejected = false;
try { Wave.apply({drive:1}, {session:{large:"x".repeat(65540)}}); }
catch { rejected = true; }
must(rejected && Wave.values.drive === 2);
return Wave.capture();
