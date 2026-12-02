// Surrogate pairs / emoji split across join parts; length UTF-16 vs bytes; boundaries.
const e = "😀";
const pad60 = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"; // 60
const r1 = pad60 + e;            // 64 bytes: join; 62 units
P(1, r1);
P(2, r1.length);
P(3, (pad60 + "é").length);       // 62 bytes: flat
P(4, (pad60 + "éé").length);      // 64 bytes: join, 62 units
P(5, (e + pad60 + e).length);
P(6, `${pad60}${e}${e}`.length);
P(7, `${pad60}${e}${e}` == pad60 + e + e);
P(8, (pad60 + e) < (pad60 + "￿"));   // UTF-16: 0xD83D < 0xFFFF -> true (bytes: F0 < EF? no)
P(9, (pad60 + "￿") < (pad60 + e));
P(10, (pad60 + "") > (pad60 + e));  // 0xE000 > 0xD83D -> true; UTF-8 bytes: EE < F0 -> differs
P(11, (pad60 + e) == pad60 + "😀");
P(12, (pad60 + e + "a").length);
P(13, `${pad60}${"𝒳"}` + `${"𝒳"}`);
P(14, (pad60 + "中文字").length);
P(15, ("中".repeat ? pad60 + "中" : 0));
// boundaries around 64
const p31 = "ppppppppppppppppppppppppppppppp"; // 31
const p32 = p31 + "p";                       // 32
P(16, p31 + p32);           // 63
P(17, p32 + p32);           // 64
P(18, p32 + p32 + "q");     // 65
P(19, (p32 + p32) == (p31 + p32 + "p"));
P(20, (p32 + p32) == (p31 + "p" + p32));
P(21, p32 + 1 + p31);
P(22, `${p32}${p32}`.length);
P(23, `${p31}${1}${p32}` == p31 + "1" + p32);
P(24, p32 + null + p32);
P(25, p32 + undefined + p32 + true);
P(26, (p32 + p32 + p32 + p32).length);
P(27, ((p32 + p32) + (p32 + p32)) == (p32 + (p32 + (p32 + p32))));
P(28, `a${p32 + p32}b${p32}c`);
P(29, `a${p32 + p32}b${p32}c`.length);
P(30, `${p32}` === p32);
export {};
