// What programs do with the packets, apart from sending them.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ChatMessage, DateTime, HistoryQuery, LoginReply, LoginStatus } from '../src/packets.js';

test('a new packet has its opcode and what it was given', () => {
  const chat = new ChatMessage({ text: 'hello', sentAt: new Date(1_700_000_000_123) });
  assert.equal(chat.header.opcode, ChatMessage.OPCODE);
  assert.equal(chat.sender, '');

  const read = ChatMessage.decode(chat.encode());
  assert.equal(read.text, 'hello');
  assert.equal(read.sentAt.toISOString(), '2023-11-14T22:13:20.123Z');
  assert.equal(new HistoryQuery({ limit: 5, before: undefined }).before, null);
  assert.deepEqual(new ChatMessage(read), read);
});

test('a moment that was read keeps its ticks until it is changed', () => {
  const chat = new ChatMessage({ sentAt: new DateTime(638_000_000_000_000_001n, 0) });
  const { sentAt } = ChatMessage.decode(chat.encode());
  assert.ok(sentAt instanceof DateTime);
  assert.deepEqual([sentAt.ticks, sentAt.kind], [638_000_000_000_000_001n, 0]);

  sentAt.setTime(0);
  const changed = ChatMessage.decode(new ChatMessage({ sentAt }).encode()).sentAt;
  assert.equal(changed.getTime(), 0);
  assert.deepEqual([DateTime.from(changed).ticks, DateTime.from(changed).kind], [621_355_968_000_000_000n, 1]);
});

test('dates before 1970 and at both ends', () => {
  for (const text of ['0001-01-01T00:00:00.000Z', '1969-12-31T23:59:59.999Z', '9999-12-31T23:59:59.999Z']) {
    const chat = new ChatMessage({ sentAt: new Date(text) });
    assert.equal(ChatMessage.decode(chat.encode()).sentAt.toISOString(), text);
  }
  for (const wrong of [new Date(NaN), new Date('0000-12-31T23:59:59.999Z'), new Date('+010000-01-01T00:00:00Z')]) {
    assert.throws(() => new ChatMessage({ sentAt: wrong }).encode(), RangeError);
  }
});

test('GUIDs are text, enums have names', () => {
  const reply = new LoginReply({ status: LoginStatus.Banned, userId: '01234567-89AB-cdef-0123-456789abcdef' });
  const read = LoginReply.decode(reply.encode());
  assert.equal(read.userId, '01234567-89ab-cdef-0123-456789abcdef');
  assert.equal(read.status, LoginStatus.Banned);
  assert.throws(() => new LoginReply({ userId: '0123' }).encode(), RangeError);
});
