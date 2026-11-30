const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {defaults,validateSettings,loadSettings,saveSettings}=require('../lib/settings.cjs');

test('settings validate audio, API URLs and models before saving',()=>{
 assert.equal(defaults.threads,4);
 for(const key of ['speechModel','batchSize','pythonExecutable','speechDevice','vad'])assert.equal(Object.hasOwn(defaults,key),false);
 assert.equal(validateSettings({...defaults,threads:4}).threads,4);
 assert.throws(()=>validateSettings({...defaults,apiBaseUrl:'http://example.org/v1'}),/HTTPS/);
 assert.equal(validateSettings({...defaults,apiBaseUrl:'http://localhost:4000/v1'}).apiProvider,'proxy');
 for(const change of [{threads:0},{micGain:4},{noiseThreshold:NaN},{apiProvider:'codex'},{apiBaseUrl:'file:///tmp/key'},{apiBaseUrl:'https://key:secret@example.org/v1'},{apiKey:'key\nheader'},{summaryModel:'model\nflag'}])assert.throws(()=>validateSettings({...defaults,...change}));
});
test('old WhisperX, Python, and batch preferences migrate while retaining user data',()=>{
 const old={...defaults,threads:3,micGain:1.5,systemGain:.7,noiseThreshold:.01,transcriptFolder:'/notes',apiKey:'saved-secret',
  speechDevice:'invalid-old-device',speechModel:'large-v3',batchSize:99,pythonExecutable:'relative-old-path',vad:'old-value'};
 const settings=validateSettings(old);
 assert.deepEqual([settings.threads,settings.micGain,settings.systemGain,settings.noiseThreshold,settings.transcriptFolder,settings.apiKey],[3,1.5,.7,.01,'/notes','saved-secret']);
 for(const key of ['speechModel','batchSize','pythonExecutable','speechDevice','vad'])assert.equal(Object.hasOwn(settings,key),false);
});
test('old CLI settings migrate while retaining audio and transcript folders',()=>{
 const next=validateSettings({threads:4,codexExecutable:'old-cli',summaryAgent:'codex',summaryEffort:'medium',vad:false});
 assert.equal(next.threads,4);assert.equal(next.apiProvider,'proxy');assert.equal(Object.hasOwn(next,'codexExecutable'),false);
});
test('settings round-trip and invalid saves leave prior settings intact', async t => {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'meeting-settings-'));t.after(()=>fs.rm(dir,{recursive:true,force:true}));
  const file=path.join(dir,'settings.json');assert.deepEqual(await loadSettings(file),defaults);
  const next={...defaults,micGain:1.5,threads:4};await saveSettings(file,next);
  await assert.rejects(saveSettings(file,{...next,systemGain:-1}));assert.deepEqual(await loadSettings(file),next);
});
test('loading saved legacy preferences applies the new defaults and retains transcript settings',async t=>{
 const dir=await fs.mkdtemp(path.join(os.tmpdir(),'meeting-settings-migration-'));t.after(()=>fs.rm(dir,{recursive:true,force:true}));
 const file=path.join(dir,'settings.json');await fs.writeFile(file,JSON.stringify({micGain:1.4,transcriptFolder:'/saved/transcripts',speechModel:'medium.en',batchSize:8,pythonExecutable:'/old/python'}));
 const settings=await loadSettings(file);assert.equal(settings.threads,4);assert.equal(settings.micGain,1.4);assert.equal(settings.transcriptFolder,'/saved/transcripts');
 for(const key of ['speechModel','batchSize','pythonExecutable'])assert.equal(Object.hasOwn(settings,key),false);
});
