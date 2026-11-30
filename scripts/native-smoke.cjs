const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {SpeechEngine}=require(process.env.MEETING_RUNTIME_DIR?path.join(process.env.MEETING_RUNTIME_DIR,'lib','speech.cjs'):'../lib/speech.cjs');
const {MODEL,verifyPreparedPayload}=require('./prepare-speech.cjs');

const SAMPLE_RATE=16000,MAX_SECONDS=6;
function shortenWav(input){
 assert.ok(input.length>=44&&input.toString('ascii',0,4)==='RIFF'&&input.toString('ascii',8,12)==='WAVE','Supply a PCM WAV file.');
 assert.equal(input.readUInt32LE(4)+8,input.length,'WAV RIFF size does not match file size.');
 let offset=12,format=null,dataHeader=-1,dataStart=-1,dataLength=-1;
 while(offset+8<=input.length){
  const id=input.toString('ascii',offset,offset+4),length=input.readUInt32LE(offset+4),start=offset+8,end=start+length;
  assert.ok(end<=input.length,'WAV chunk exceeds file size.');
  if(id==='fmt '){
   assert.ok(length>=16,'WAV format chunk is incomplete.');
   format={codec:input.readUInt16LE(start),channels:input.readUInt16LE(start+2),rate:input.readUInt32LE(start+4),bits:input.readUInt16LE(start+14)};
  }else if(id==='data'&&dataStart<0){dataHeader=offset;dataStart=start;dataLength=length;}
  offset=end+(length&1);
 }
 assert.ok(format&&dataStart>=0,'WAV is missing its format or audio data.');
 assert.equal(format.codec,1,'Smoke sample must use PCM encoding.');
 assert.equal(format.channels,1,'Smoke sample must be mono.');
 assert.equal(format.rate,SAMPLE_RATE,'Smoke sample must use 16-kHz audio.');
 assert.equal(format.bits,16,'Smoke sample must use 16-bit audio.');
 assert.equal(dataLength%2,0,'WAV audio data is not frame aligned.');
 const samples=Math.floor(dataLength/(format.bits/8)),limit=SAMPLE_RATE*MAX_SECONDS;
 const outputLength=dataLength>limit*2?limit*2:dataLength,header=Buffer.from(input.subarray(0,dataStart));
 header.writeUInt32LE(outputLength, dataHeader+4);
 const trailing=input.subarray(dataStart+dataLength+(dataLength&1));
 const output=Buffer.concat([header,input.subarray(dataStart,dataStart+outputLength),outputLength&1?Buffer.from([0]):Buffer.alloc(0),trailing]);
 output.writeUInt32LE(output.length-8,4);
 assert.ok(samples>0,'Smoke sample contains no audio frames.');
 return output;
}
async function prepareSmokeWav(source,destination){await fs.writeFile(destination,shortenWav(await fs.readFile(source)));}
async function speech(sample){
 assert.ok(sample,'Supply a public English 16-kHz WAV sample.');
 const root=path.resolve(__dirname,'..'),worker=path.join(root,'resources','runtime','native','meeting-speech-worker'+(process.platform==='win32'?'.exe':''));
 const model=path.join(root,'resources','models',MODEL);
 process.env.MEETING_SPEECH_WORKER=process.env.MEETING_SPEECH_WORKER||worker;
 process.env.MEETING_MODEL_CACHE=process.env.MEETING_MODEL_CACHE||model;
 await verifyPreparedPayload(process.env.MEETING_SPEECH_WORKER,process.env.MEETING_MODEL_CACHE);
 const temporary=await fs.mkdtemp(path.join(os.tmpdir(),'meeting-speech-smoke-'));
 const wav=path.join(temporary,'sample.wav'),engine=new SpeechEngine(path.join(root,'resources'));
 try{
  await prepareSmokeWav(path.resolve(sample),wav);
  await engine.start();
  const started=Date.now(),segments=await engine.transcribe(wav);
  assert.ok(segments.some(segment=>segment.text.trim().length>3),'No English speech recognized.');
  assert.ok(segments.every(segment=>Number.isFinite(segment.start)&&Number.isFinite(segment.end)));
  console.log(JSON.stringify({elapsedMs:Date.now()-started,text:segments.map(segment=>segment.text).join(' '),tokenTiming:segments.some(segment=>segment.words?.some(word=>Number.isFinite(word.start)))}));
 }catch(error){console.error(engine.log);throw error;}
 finally{engine.close();await fs.rm(temporary,{recursive:true,force:true});}
}
if(require.main===module)speech(process.argv[2]).catch(error=>{console.error(error.message);process.exitCode=1;});
module.exports={shortenWav,prepareSmokeWav,speech};
