const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {Readable}=require('node:stream');
const {pipeline}=require('node:stream/promises');
const vm=require('node:vm');
const {verifyArchive,verifyPreparedPayload,archiveMembers,MODEL_SHA256,MODEL_FILES}=require('../scripts/prepare-speech.cjs');
test('model download closes its stream before checking the archive hash',async t=>{
 const root=await fs.mkdtemp(path.join(os.tmpdir(),'meeting-download-'));t.after(()=>fs.rm(root,{recursive:true,force:true}));
 const filename=path.join(root,'model.tar.bz2');let checked=false,handle,output,timer;
 const source=await fs.readFile(path.join(__dirname,'..','scripts','prepare-speech.cjs'),'utf8');
 const context=vm.createContext({fs:{...fs,open:async(...args)=>{handle=await fs.open(...args);const create=handle.createWriteStream.bind(handle);handle.createWriteStream=options=>{output=create(options);return output;};return handle;}},path,Readable,pipeline,AbortSignal,ARCHIVE_URL:'unused',fetch:async()=>({ok:true,body:Readable.toWeb(Readable.from([Buffer.from('model bytes')]))}),verifyArchive:async file=>{assert.equal(await fs.readFile(file,'utf8'),'model bytes');checked=true;}});
 vm.runInContext(source.slice(source.indexOf('async function downloadArchive('),source.indexOf('async function extractModel(')),context);
 try{await Promise.race([context.downloadArchive(filename),new Promise((_resolve,reject)=>{timer=setTimeout(()=>reject(new Error('Download file close stalled')),1000);})]);assert.equal(checked,true);assert.equal(await fs.readFile(filename,'utf8'),'model bytes');}
 finally{clearTimeout(timer);output?.destroy();await handle?.close().catch(()=>{});}
});

test('speech payload requires the pinned model archive, native worker, and four model files',async t=>{
 const root=await fs.mkdtemp(path.join(os.tmpdir(),'meeting-speech-package-'));t.after(()=>fs.rm(root,{recursive:true,force:true}));
 const archive=path.join(root,'model.tar.bz2');await fs.writeFile(archive,'archive bytes');
 assert.equal(MODEL_SHA256,'78e2b79fcf7271553a74402a76b771b09ea40117a39566a79f52235b23db6358');
 await assert.rejects(verifyArchive(archive),/SHA256 mismatch/i);
 const worker=path.join(root,'runtime','native','meeting-speech-worker.exe');
 const model=path.join(root,'models','nemotron-speech-streaming-en-0.6b');
 const executable=process.platform==='win32'?Buffer.from([0x4d,0x5a,1,0,0,0,0,0]):process.platform==='darwin'?Buffer.from([0xcf,0xfa,0xed,0xfe,0x0c,0,0,1]):Buffer.from([0x7f,0x45,0x4c,0x46,1,0,0,0]);
 await fs.mkdir(path.dirname(worker),{recursive:true});await fs.writeFile(worker,executable);
 await fs.mkdir(model,{recursive:true});for(const name of MODEL_FILES)await fs.writeFile(path.join(model,name),Buffer.from([1]));
 await verifyPreparedPayload(worker,model);
 await fs.rm(path.join(model,'joiner.int8.onnx'));
 await assert.rejects(verifyPreparedPayload(worker,model),/joiner.int8.onnx/);
});
test('model archive listing accepts only the four files and optional provenance README',()=>{
 const names=['bundle/encoder.int8.onnx','bundle/decoder.int8.onnx','bundle/joiner.int8.onnx','bundle/tokens.txt','bundle/README.md'];
 assert.deepEqual([...archiveMembers(names.join('\n')).keys()].sort(),[...MODEL_FILES,'README.md'].sort());
 assert.deepEqual([...archiveMembers(names.slice(0,4).join('\n')).keys()],MODEL_FILES);
 assert.throws(()=>archiveMembers(['../encoder.int8.onnx',...names.slice(1)].join('\n')),/Unsafe/);
 assert.deepEqual([...archiveMembers([...names,'bundle/test_wavs/0.wav'].join('\n')).keys()].sort(),[...MODEL_FILES,'README.md'].sort());
});
