// The bank and FMOD mixer remain unchanged. Only the HTML5 slow-path transport
// is replaced: bounded queued PCM, no slice/copy allocation per render quantum.
export const BUFFERED_AUDIO_PROCESSOR=String.raw`
class BufferedFmodOutput extends AudioWorkletProcessor {
 constructor(options){super();this.channels=Number(options.outputChannelCount[0]);this.queue=[];this.offset=0;this.pending=0;this.blockSize=0;this.started=false;this.last=new Float32Array(this.channels);this.fade=0;this.stats={underrunFrames:0,underrunBursts:0,frames:0,maxQueuedFrames:0};this.report=0;
  this.port.onmessage=({data})=>{
   if(data?.type==='reset'){this.queue.length=0;this.offset=0;this.pending=0;this.started=false;this.fade=0;this.last.fill(0);return;}
   if(data instanceof Float32Array){this.pending=Math.max(0,this.pending-1);this.blockSize=data.length/this.channels;if(this.queue.length<5)this.queue.push(data);}
  };
 }
 process(inputs,outputs){const output=outputs[0];if(!output.length)return true;const n=output[0].length;
  if(this.blockSize)while(this.queue.length+this.pending<3){this.pending++;this.port.postMessage({type:'pull'});}
  this.stats.maxQueuedFrames=Math.max(this.stats.maxQueuedFrames,this.queue.length*this.blockSize);
  const data=this.queue[0];
  if(data){if(!this.started){this.started=true;this.fade=0;}
   for(let c=0;c<output.length;c++){const out=output[c],base=c*this.blockSize+this.offset;for(let i=0;i<n;i++)out[i]=data[base+i]*Math.min(1,(this.fade+i+1)/256);this.last[c]=out[n-1];}
   this.fade+=n;this.offset+=n;if(this.offset>=this.blockSize){this.queue.shift();this.offset=0;}
  }else{if(this.started){this.stats.underrunBursts++;this.started=false;}this.stats.underrunFrames+=n;
   for(let c=0;c<output.length;c++){const v=this.last[c];for(let i=0;i<n;i++)output[c][i]=v*(1-(i+1)/n);this.last[c]=0;}
  }
  this.stats.frames+=n;this.report+=n;if(this.report>=sampleRate/2){this.report=0;this.port.postMessage({type:'stats',...this.stats,queuedFrames:this.queue.length*this.blockSize});}return true;
 }
}
registerProcessor('audio-processor',BufferedFmodOutput);`;
export function prepareBufferedOutput(F){
 if(F.mSharedArrayBuffers)return false;
 if(F.mUrl)URL.revokeObjectURL(F.mUrl);
 F.mUrl=URL.createObjectURL(new Blob([BUFFERED_AUDIO_PROCESSOR],{type:'application/javascript'}));return true;
}
export function bindBufferedOutput(owner){
 const F=owner.F;owner.outputStats={underrunFrames:0,underrunBursts:0,frames:0};
 F.mWorkletNode.port.onmessage=({data})=>{
  if(data?.type==='stats'){owner.outputStats=data;return;}
  if(data?.type==='pull'){F.FMOD_JS_MixerSlowpathFunction();F.mWorkletNode.port.postMessage(F.mOutputData);}
 };
 owner.bufferedOutput=true;
}
