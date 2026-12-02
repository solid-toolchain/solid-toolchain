// Round 3: joins (>= 64 bytes) vs literals and each other.
const A = "a".repeat(1); // not folded (call) -- control
const a32 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const b32 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const lit64 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaabbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const j64 = a32 + b32;          // join (64 bytes)
const j63 = a32 + "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"; // 63: flat copy
P(1, j64 == lit64);
P(2, j64 != lit64);
P(3, lit64 == j64);
P(4, j64 == (a32 + b32));
P(5, j64 === lit64);
P(6, j64 == j64);
P(7, (a32 + b32) == (a32 + b32));
P(8, j63 == "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaabbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
// numeric-looking ropes
const sp = "                                                               "; // 63 spaces
const j1 = sp + "1";            // 64 bytes join, ToNumber 1
P(9, j1 == "1");
P(10, j1 == 1);
P(11, j1 == (sp + "1"));
P(12, j1 != "1");
P(13, (sp + "1") == ("1" + sp));
P(14, j1 == true);
P(15, j1 === "1");
// rope vs number / bool / null
P(16, (sp + "0") == 0);
P(17, (sp + "0") == false);
P(18, j64 == null);
P(19, j64 == undefined);
// relational
P(20, j64 < lit64);
P(21, j64 <= lit64);
P(22, (a32 + "c" + b32) > j64);
P(23, j1 < 2);
P(24, j1 > "0");
// length / typeof / truthiness
P(25, j64.length);
P(26, typeof j64);
P(27, !j64);
P(28, j64 ? 1 : 2);
P(29, j64 && "x");
P(30, j64 || "x");
P(31, j64 ?? "x");
// unary on ropes
P(32, +j1);
P(33, -j1);
P(34, ~j1);
P(35, +j64);
P(36, j1 * 2);
P(37, j1 - 1);
P(38, j1 + 1);
P(39, j1 ** 2);
P(40, j1 | 0);
// OneOf of ropes, dedup and compare
function u() { return globalThis.__u; }
const o = u() ? j64 : lit64;   // same text: Known
P(41, o);
P(42, (u() ? j64 : j1) == lit64);
P(43, (u() ? j64 : j1) === lit64);
P(44, (u() ? (a32 + b32) : (a32 + b32)) + "!");
P(45, `${u() ? j64 : lit64}` == lit64);
P(46, String(j64) == lit64);
P(47, (u() ? j64 : "x") != lit64);
P(48, (j64 + "") == lit64);
P(49, (j1 + "") == 1);
P(50, [j64].length);
export {};
