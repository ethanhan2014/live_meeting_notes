const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const os=require('node:os');
const path=require('node:path');
const {SpeechEngine}=require('../lib/speech.cjs');
const fixture=path.join(__dirname,'fixtures','speech-worker.cjs');
const resources=path.join(__dirname,'..','resources');
function engine(t,options={}){const value=new SpeechEngine(resources,{worker:{command:process.execPath,args:[fixture]},...options});t.after(()=>value.close());return value;}
test('native worker starts once, sends fixed Nemotron settings, and restarts after close',async t=>{
 const value=engine(t,{threads:3});await Promise.all([value.start(),value.start()]);assert.equal(value.ready,true);
 const segments=await value.transcribe('sample.wav');assert.equal(segments[0].text,'nemotron-speech-streaming-en-0.6b|'+Math.min(3,os.availableParallelism())+'|'+path.join(resources,'models','nemotron-speech-streaming-en-0.6b'));assert.equal(segments[0].words[0].word,' Hello world');
 value.close();assert.equal(value.ready,false);await value.start();assert.equal(value.ready,true);
});
test('capture stop delivers the last audio frame before acknowledging Stop',async t=>{
 const frames=[],value=engine(t,{onAudio:frame=>frames.push(frame)});
 assert.equal((await value.devices())[0].id,'mic');await value.stopCapture();assert.deepEqual(frames[0].pcm,[.1,.2]);
});
test('native worker defaults to the source or packaged location',()=>{
 const previous=process.env.MEETING_SPEECH_WORKER,existsSync=fs.existsSync,root=path.join(__dirname,'..'),executable='meeting-speech-worker'+(process.platform==='win32'?'.exe':'');
 delete process.env.MEETING_SPEECH_WORKER;
 try{
  fs.existsSync=()=>false;assert.equal(new SpeechEngine(resources).worker.command,path.join(root,'native','target','release',executable));
  fs.existsSync=filename=>filename===path.join(root,'manifest.json');assert.equal(new SpeechEngine(resources).worker.command,path.join(root,'native',executable));
 }finally{fs.existsSync=existsSync;if(previous===undefined)delete process.env.MEETING_SPEECH_WORKER;else process.env.MEETING_SPEECH_WORKER=previous;}
});
test('MEETING_SPEECH_WORKER overrides the executable path',t=>{
 const previous=process.env.MEETING_SPEECH_WORKER;process.env.MEETING_SPEECH_WORKER=path.join(__dirname,'custom-speech-worker');
 t.after(()=>{if(previous===undefined)delete process.env.MEETING_SPEECH_WORKER;else process.env.MEETING_SPEECH_WORKER=previous;});
 const value=new SpeechEngine(resources);t.after(()=>value.close());assert.equal(value.worker.command,process.env.MEETING_SPEECH_WORKER);assert.deepEqual(value.worker.args,[]);
});
test('missing native worker fails clearly and permits retry',async t=>{
 const value=engine(t,{worker:{command:path.join(__dirname,'missing-speech-worker'),args:[]}});
 await assert.rejects(value.start(),/speech worker|ENOENT/i);await assert.rejects(value.start(),/speech worker|ENOENT/i);assert.equal(value.ready,false);
});
test('closing the worker rejects pending requests',async t=>{
 const value=engine(t);const pending=value.start();value.close();await assert.rejects(pending,/closed/);
});
test('speech validates inference thread settings and ignores retired options',()=>{
 for(const options of [{threads:0},{threads:17}])assert.throws(()=>new SpeechEngine('unused',options),/settings/);
 assert.doesNotThrow(()=>new SpeechEngine('unused',{threads:4,speechModel:'legacy',batchSize:0,pythonExecutable:'legacy'}));
});
test('portable speech uses its bundled model cache',async t=>{
 const previous=process.env.MEETING_MODEL_CACHE;process.env.MEETING_MODEL_CACHE=path.join(__dirname,'portable-models','nemotron-speech-streaming-en-0.6b');
 t.after(()=>{if(previous===undefined)delete process.env.MEETING_MODEL_CACHE;else process.env.MEETING_MODEL_CACHE=previous;});
 const value=new SpeechEngine(resources);let options;value.request=(method,input)=>{options=input;return Promise.resolve();};
 await value.start();assert.equal(options.cache,process.env.MEETING_MODEL_CACHE);assert.equal(options.speechModel,'nemotron-speech-streaming-en-0.6b');
});
test('model loading reports progress and clears it when ready',async t=>{
 const states=[],value=engine(t,{onState:state=>states.push(state)});await value.start();
 assert.ok(states.some(state=>state.progress==='Loading speech model…'&&!state.ready));
 assert.equal(states.at(-1).progress,'');assert.equal(states.at(-1).ready,true);
});
test('a stalled worker reports a timeout and can restart',async t=>{
 const value=engine(t);await value.start();
 await assert.rejects(value.request('hang',null,20),/timed out/);
 assert.equal(value.ready,false);await value.start();assert.equal(value.ready,true);
});
