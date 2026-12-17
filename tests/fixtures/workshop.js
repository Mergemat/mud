const buttons=Object.fromEntries([...document.querySelectorAll('button')].map(b=>[b.textContent,b]));
const click=(key)=>buttons[key].click();
const initial=MUD.capture();
const must=(ok)=>{if(!ok) throw new Error(JSON.stringify(MUD.capture()))};
let count=0;
const off=MUD.subscribe(()=>++count);
click("Flutter");must(count===2 && MUD.values.drive===14);
click("B");must(MUD.values.drive===initial.drive);
click("Pulse");click("A");must(MUD.values.drive===14);
click("B");must(MUD.values.drive===2 && MUD.values.route===0);
click("Undo");must(MUD.values.drive===14);click("Redo");must(MUD.values.drive===2);
off();
const bank = MUDPresets();
bank.save("Mix", ["mix"]);
const saved = JSON.stringify(bank);
MUD.set("mix", .1);
MUD.set("drive", 5);
MUDPresets(JSON.parse(saved)).load("Mix");
must(MUD.values.mix === 1 && MUD.values.drive === 5);

const options = {ids:["drive"], key:"test"};
const first = MUDCompare(options);
MUD.set("drive", 2);
first.swap();
must(MUD.values.drive === 5);
first.dispose();
const second = MUDCompare(options);
must(second.active === "B");
second.swap();
must(MUD.values.drive === 2);
second.dispose();

let rejected = false;
try { MUD.apply({drive:1}, {session:{large:"x".repeat(65540)}}); }
catch { rejected = true; }
must(rejected && MUD.values.drive === 2);
return MUD.capture();
