const {test}=require('node:test');
const assert=require('node:assert/strict');
const {shortenWav}=require('../scripts/native-smoke.cjs');

function wav(seconds){
 const data=Buffer.alloc(16000*2*seconds),header=Buffer.alloc(44);
 header.write('RIFF',0);header.writeUInt32LE(header.length+data.length-8,4);header.write('WAVEfmt ',8);header.writeUInt32LE(16,16);
 header.writeUInt16LE(1,20);header.writeUInt16LE(1,22);header.writeUInt32LE(16000,24);header.writeUInt32LE(32000,28);
 header.writeUInt16LE(2,32);header.writeUInt16LE(16,34);header.write('data',36);header.writeUInt32LE(data.length,40);
 return Buffer.concat([header,data]);
}
test('native smoke clamps public PCM audio to the worker six-second limit',()=>{
 const trimmed=shortenWav(wav(8));
 assert.equal(trimmed.readUInt32LE(40),16000*2*6);
 assert.equal(trimmed.readUInt32LE(4),trimmed.length-8);
 assert.equal(shortenWav(wav(3)).length,wav(3).length);
 assert.throws(()=>shortenWav(Buffer.from('not wav')),/PCM WAV/);
});
