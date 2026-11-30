const fs=require('node:fs/promises');
const path=require('node:path');
const crypto=require('node:crypto');
const {createReadStream}=require('node:fs');
const {spawn,spawnSync}=require('node:child_process');
const {pipeline}=require('node:stream/promises');
const {Readable}=require('node:stream');

const ARCHIVE='sherpa-onnx-nemotron-speech-streaming-en-0.6b-560ms-int8-2026-04-25.tar.bz2';
const ARCHIVE_URL='https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/'+ARCHIVE;
const MODEL='nemotron-speech-streaming-en-0.6b';
const MODEL_SHA256='78e2b79fcf7271553a74402a76b771b09ea40117a39566a79f52235b23db6358';
const MODEL_FILES=['encoder.int8.onnx','decoder.int8.onnx','joiner.int8.onnx','tokens.txt'];
const ALLOWED_FILES=new Set([...MODEL_FILES,'README.md']);
const tar=process.platform==='win32'?'tar.exe':'tar';

async function hashFile(filename){
 const hash=crypto.createHash('sha256');
 for await(const chunk of createReadStream(filename))hash.update(chunk);
 return hash.digest('hex');
}
async function verifyArchive(filename){
 const actual=await hashFile(filename);
 if(actual!==MODEL_SHA256)throw new Error('Nemotron archive SHA256 mismatch: '+actual);
 return actual;
}
function verifyNativeBytes(bytes,platform=process.platform){
 if(!bytes.length)throw new Error('Native speech worker is empty.');
 if(platform==='win32'&&!(bytes.length>=2&&bytes[0]===0x4d&&bytes[1]===0x5a))throw new Error('Native speech worker is not a Windows executable.');
 if(platform==='darwin'&&!(bytes.length>=8&&bytes.readUInt32LE(0)===0xfeedfacf&&bytes.readUInt32LE(4)===0x100000c))throw new Error('Native speech worker is not an Apple Silicon Mach-O executable.');
 if(platform==='linux'&&!(bytes.length>=4&&bytes.subarray(0,4).equals(Buffer.from([0x7f,0x45,0x4c,0x46]))))throw new Error('Native speech worker is not an ELF executable.');
}
async function verifyNativeFile(filename){
 const stat=await fs.stat(filename);
 if(!stat.isFile()||stat.size<8)throw new Error('Native speech worker is missing or too small.');
 const handle=await fs.open(filename,'r'),bytes=Buffer.alloc(8);
 try{await handle.read(bytes,0,bytes.length,0);}finally{await handle.close();}
 verifyNativeBytes(bytes);
 return stat.size;
}
async function verifyPreparedPayload(worker,modelDirectory){
 const workerBytes=await verifyNativeFile(worker);
 const entries=await fs.readdir(modelDirectory,{withFileTypes:true});
 const names=entries.map(entry=>entry.name).sort();
 for(const required of MODEL_FILES){
  const entry=entries.find(item=>item.name===required);
  if(!entry?.isFile()||(await fs.stat(path.join(modelDirectory,required))).size===0)throw new Error('Prepared model is missing or empty: '+required);
 }
 for(const entry of entries)if(!ALLOWED_FILES.has(entry.name)||!entry.isFile())throw new Error('Unexpected prepared model entry: '+entry.name);
 return {workerBytes,modelFiles:names};
}
function command(commandName,args,options={}){
 const result=spawnSync(commandName,args,{encoding:'utf8',maxBuffer:4*1024*1024,...options});
 if(result.error||result.status!==0)throw new Error(commandName+' failed: '+(result.error?.message||result.stderr||result.stdout));
 return result.stdout;
}
function archiveMembers(listing){
 const found=new Map();
 for(const original of listing.split(/\r?\n/).filter(Boolean)){
  const member=original.replace(/\\/g,'/');
  if(member.startsWith('/')||/^[A-Za-z]:/.test(member))throw new Error('Unsafe model archive path: '+original);
  const parts=member.replace(/^\.\//,'').split('/').filter(Boolean);
  if(!parts.length||parts.some(part=>part==='.'||part==='..'))throw new Error('Unsafe model archive path: '+original);
  if(original.endsWith('/')||member.endsWith('/'))continue;
  const name=parts.at(-1);
  if(!ALLOWED_FILES.has(name))continue;
  if(found.has(name))throw new Error('Duplicate model archive file: '+name);
  found.set(name,original);
 }
 for(const name of MODEL_FILES)if(!found.has(name))throw new Error('Model archive is missing '+name);
 return found;
}
async function downloadArchive(filename){
 const partial=filename+'.partial';
 await fs.mkdir(path.dirname(filename),{recursive:true});
 let handle,created=false;
 try{
  handle=await fs.open(partial,'wx');created=true;
  const response=await fetch(ARCHIVE_URL,{signal:AbortSignal.timeout(30*60*1000)});
  if(!response.ok||!response.body)throw new Error('Could not download Nemotron archive: HTTP '+response.status);
  await pipeline(Readable.fromWeb(response.body),handle.createWriteStream({autoClose:false}));
  await handle.close();handle=undefined;
  await verifyArchive(partial);
  await fs.rename(partial,filename);
 }catch(error){
  await handle?.close().catch(()=>{});
  if(created)await fs.rm(partial,{force:true});
  throw error;
 }
}
async function extractModel(archive,modelDirectory,members){
 const parent=path.dirname(modelDirectory),stage=path.join(parent,'.'+MODEL+'-'+process.pid+'.tmp');
 await fs.mkdir(parent,{recursive:true});
 await fs.rm(stage,{recursive:true,force:true});await fs.mkdir(stage,{recursive:true});
 const scratch=await fs.mkdtemp(path.join(parent,'.sherpa-extract-'));
 try{
  command(tar,['-xjf',archive,'-C',scratch,'--',...members.values()]);
  for(const [name,member] of members){
   const normalized=member.replace(/\\/g,'/').replace(/^\.\//,'');
   await fs.copyFile(path.join(scratch,...normalized.split('/')),path.join(stage,name));
  }
  await verifyModelDirectory(stage);
  const backup=path.join(parent,'.'+MODEL+'-'+process.pid+'.old');
  await fs.rm(backup,{recursive:true,force:true});
  let backedUp=false;
  try{
   try{await fs.rename(modelDirectory,backup);backedUp=true;}catch(error){if(error.code!=='ENOENT')throw error;}
   await fs.rename(stage,modelDirectory);
   await fs.rm(backup,{recursive:true,force:true});
  }catch(error){
   if(backedUp)await fs.rename(backup,modelDirectory).catch(()=>{});
   throw error;
  }
 }finally{await fs.rm(stage,{recursive:true,force:true});await fs.rm(scratch,{recursive:true,force:true});}
}
async function verifyModelDirectory(modelDirectory,requireReadme=false){
 const entries=await fs.readdir(modelDirectory,{withFileTypes:true});
 for(const name of MODEL_FILES){
  const entry=entries.find(item=>item.name===name);
  if(!entry?.isFile()||(await fs.stat(path.join(modelDirectory,name))).size===0)throw new Error('Prepared model is missing or empty: '+name);
 }
 if(requireReadme){
  const readme=entries.find(item=>item.name==='README.md');
  if(!readme?.isFile()||(await fs.stat(path.join(modelDirectory,'README.md'))).size===0)throw new Error('Prepared model is missing README.md.');
 }
 for(const entry of entries)if(!ALLOWED_FILES.has(entry.name)||!entry.isFile())throw new Error('Unexpected prepared model entry: '+entry.name);
}
async function prepareSpeech(root=path.resolve(__dirname,'..')){
 const archive=path.join(root,'resources','downloads',ARCHIVE);
 const partial=archive+'.partial';
 try{await fs.access(archive);}catch(error){
  if(error.code!=='ENOENT')throw error;
  try{await fs.access(partial);throw new Error('Nemotron archive download is already in progress: '+partial+'; retry after it completes.');}
  catch(partialError){if(partialError.code!=='ENOENT')throw partialError;}
  await downloadArchive(archive);
 }
 await verifyArchive(archive);
 const members=archiveMembers(command(tar,['-tjf',archive]));
 const modelDirectory=path.join(root,'resources','models',MODEL);
 let valid=false;try{await verifyModelDirectory(modelDirectory,members.has('README.md'));valid=true;}catch{}
 if(!valid)await extractModel(archive,modelDirectory,members);
 command(process.platform==='win32'?'cargo.exe':'cargo',['build','--release','--manifest-path',path.join(root,'native','Cargo.toml')],{cwd:root,stdio:'inherit'});
 const filename='meeting-speech-worker'+(process.platform==='win32'?'.exe':'');
 const built=path.join(root,'native','target','release',filename);
 await verifyNativeFile(built);
 const worker=path.join(root,'resources','runtime','native',filename);
 await fs.mkdir(path.dirname(worker),{recursive:true});await fs.copyFile(built,worker);
 if(process.platform!=='win32')await fs.chmod(worker,0o755);
 const content=await verifyPreparedPayload(worker,modelDirectory);
 console.log('Prepared sherpa-onnx Nemotron '+JSON.stringify(content));
 return {archive,modelDirectory,worker};
}
if(require.main===module)prepareSpeech().catch(error=>{console.error(error.message);process.exitCode=1;});
module.exports={ARCHIVE,MODEL,MODEL_FILES,MODEL_SHA256,verifyArchive,verifyNativeBytes,verifyNativeFile,verifyPreparedPayload,archiveMembers,prepareSpeech};
