// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

import assert from 'node:assert/strict';
import { AllTypes } from './packets.ts';

const data = new Uint8Array(Buffer.from(process.argv[2]!, 'hex'));

const pkt = AllTypes.decode(data);
console.log(`i32=${pkt.i32}\nu64=${pkt.u64}\nf32=${pkt.f32}\nf64=${pkt.f64}\ntext=${pkt.text}`);
console.log(`maybe=${pkt.maybe}\nmaybe_not=${pkt.maybeNot}\nnumbers=${pkt.numbers}\nwords=${pkt.words}\nlast=${pkt.last}`);
console.log(Buffer.from(pkt.encode()).toString('hex').toUpperCase());

for (let i = 0; i < data.length; i++) {
  assert.throws(() => AllTypes.decode(data.subarray(0, i)), RangeError);
  const original = data[i]!;
  for (const damage of [0x00, 0x7f, 0x80, 0xff, original + 1]) {
    data[i] = damage;
    try {
      AllTypes.decode(data);
    } catch (error) {
      assert.ok(error instanceof RangeError, String(error));
    }
  }
  data[i] = original;
}
