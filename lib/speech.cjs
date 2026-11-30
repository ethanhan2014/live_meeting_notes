const {spawn}=require('node:child_process');
const {createInterface}=require('node:readline');
const fs=require('node:fs');
const path=require('node:path');
const os=require('node:os');
const model='nemotron-speech-streaming-en-0.6b';

class SpeechEngine {
  constructor(resources,{threads=4,worker,onState=()=>{},onAudio=()=>{},onCaptureError=()=>{}}={}) {
    if(!Number.isInteger(threads)||threads<1||threads>16)throw new TypeError('Invalid speech settings.');
    this.resources=resources;this.options={threads:Math.min(threads,os.availableParallelism()),speechModel:model};
    const executable='meeting-speech-worker'+(process.platform==='win32'?'.exe':'');
    const root=path.resolve(__dirname,'..'),source=path.join(root,'native','target','release',executable),bundled=path.join(root,'native',executable);
    this.worker=worker||{command:process.env.MEETING_SPEECH_WORKER||(fs.existsSync(path.join(root,'manifest.json'))?bundled:source),args:[]};
    if(typeof this.worker.command!=='string'||!this.worker.command||!Array.isArray(this.worker.args)||this.worker.args.some(arg=>typeof arg!=='string'))throw new TypeError('Invalid speech worker command.');
    this.onState=onState;this.onAudio=onAudio;this.onCaptureError=onCaptureError;
    this.child=null;this.requests=new Map();this.sequence=0;this._ready=false;this.failure=null;this.starting=null;this.log='';this.progress='';
  }
  get ready(){return this._ready&&this.child!==null&&!this.failure;}
  state(){this.onState({ready:this.ready,failure:this.failure,progress:this.progress});}
  launch(){
    if(this.child)return;
    this.failure=null;
    const child=spawn(this.worker.command,this.worker.args,{windowsHide:true,stdio:['pipe','pipe','pipe']});this.child=child;
    const fail=error=>{if(this.child!==child)return;this.child=null;this._ready=false;this.failure=error;this.progress='';for(const pending of this.requests.values())pending.reject(error);this.requests.clear();child.kill();this.state();};
    child.on('error',error=>fail(new Error('Could not start speech worker: '+error.message)));
    child.on('exit',code=>fail(new Error('Speech worker exited ('+code+'). '+this.log.slice(-1500))));
    child.stdin.on('error',fail);child.stderr.on('data',data=>{this.log=(this.log+data).slice(-4000);});
    createInterface({input:child.stdout}).on('line',line=>{
      if(this.child!==child)return;
      try{
        if(Buffer.byteLength(line)>2*1024*1024)throw new Error('Speech worker response too large.');
        const value=JSON.parse(line);
        if(value.event==='progress'){if(typeof value.value!=='string'||value.value.length>200)throw new Error('Invalid speech progress.');this.progress=value.value;this.state();return;}
        if(value.event==='audio'){this.onAudio(value.value);return;}
        if(value.event==='capture-error'){this.onCaptureError(value.value);return;}
        const pending=this.requests.get(value.id);if(!pending)return;this.requests.delete(value.id);
        if(value.error)pending.reject(new Error(String(value.error)));else pending.resolve(value.value);
      }catch(error){fail(error);}
    });
  }
  request(method,value,timeout=120000){
    this.launch();const id=++this.sequence,child=this.child;
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>{this.requests.get(id)?.reject(new Error('Speech worker request timed out; pending audio is preserved.'));this.requests.delete(id);this.close();},timeout);
      this.requests.set(id,{resolve:value=>{clearTimeout(timer);resolve(value);},reject:error=>{clearTimeout(timer);reject(error);}});
      child.stdin.write(JSON.stringify({id,method,value})+'\n',error=>{if(error){this.requests.get(id)?.reject(error);this.requests.delete(id);}});
    });
  }
  start(){
    if(this.ready)return Promise.resolve();if(this.starting)return this.starting;
    const loading=this.request('load',{...this.options,cache:process.env.MEETING_MODEL_CACHE||path.join(this.resources,'models',model)},600000);const child=this.child;
    this.starting=loading.then(()=>{if(this.child!==child)throw new Error('Speech model closed.');this._ready=true;this.failure=null;this.progress='';this.state();}).catch(error=>{if(this.child===child){this._ready=false;this.failure=error;this.progress='';this.state();}throw error;}).finally(()=>{if(this.child===child||!this.child)this.starting=null;});
    return this.starting;
  }
  async transcribe(filename){
    if(!this.ready)throw this.failure||new Error('Speech worker is not running.');
    const segments=await this.request('transcribe',filename);
    if(!Array.isArray(segments)||segments.some(s=>!Number.isFinite(s.start)||!Number.isFinite(s.end)||s.start<0||s.end<s.start||typeof s.text!=='string'))throw new Error('Speech worker returned invalid transcript data.');
    return segments;
  }
  devices(){return this.request('devices',null,30000);}
  async startCapture(settings){this.progress='Opening microphone and system audio…';this.state();try{return await this.request('capture-start',settings,30000);}finally{this.progress='';this.state();}}
  stopCapture(){return this.child?this.request('capture-stop',null,15000):Promise.resolve();}
  captureSettings(value){return this.request('capture-settings',value,15000);}
  close(){
    const child=this.child;this.child=null;this._ready=false;this.starting=null;this.failure=null;this.progress='';
    for(const pending of this.requests.values())pending.reject(new Error('Speech model closed.'));this.requests.clear();child?.kill();this.state();
  }
}
module.exports={SpeechEngine};
