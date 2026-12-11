// Shows model files in 3D with three.js, and draws thumbnails from them.
// three.js is loaded only when a model is shown, so other pages stay small.

import type { Object3D, PerspectiveCamera, WebGLRenderer } from 'three';
import { serverUrl } from '#lib/api/client.ts';

type Three = typeof import('three');

let threePromise: Promise<Three> | null = null;
function loadThree(): Promise<Three> {
	threePromise ??= import('three');
	return threePromise;
}

/** The colour models are drawn in, when the file has none of its own. */
const MODEL_COLOR = 0xf97316;

/** Reads a model file into a three.js object, standing on the floor (y = 0). */
export async function loadModel(url: string, format: string): Promise<Object3D> {
	const THREE = await loadThree();
	const res = await fetch(serverUrl(url));
	if (!res.ok) throw new Error(`Could not load the file (${res.status}).`);
	const data = await res.arrayBuffer();
	const material = new THREE.MeshStandardMaterial({
		color: MODEL_COLOR,
		roughness: 0.6,
		metalness: 0.05
	});
	let object: Object3D;
	if (format === 'stl') {
		const { STLLoader } = await import('three/examples/jsm/loaders/STLLoader.js');
		const geometry = new STLLoader().parse(data);
		geometry.computeVertexNormals();
		object = new THREE.Mesh(geometry, material);
		// Slicers are Z-up; three.js is Y-up.
		object.rotation.x = -Math.PI / 2;
	} else if (format === '3mf') {
		const { ThreeMFLoader } = await import('three/examples/jsm/loaders/3MFLoader.js');
		object = new ThreeMFLoader().parse(data);
		object.rotation.x = -Math.PI / 2;
		// Parts without a colour of their own get ours.
		object.traverse((o) => {
			const mesh = o as import('three').Mesh;
			if (!mesh.isMesh) return;
			const m = mesh.material as import('three').MeshStandardMaterial | undefined;
			if (!m || !('color' in m) || m.color.getHex() === 0xffffff) mesh.material = material;
		});
	} else if (format === 'obj') {
		const { OBJLoader } = await import('three/examples/jsm/loaders/OBJLoader.js');
		object = new OBJLoader().parse(new TextDecoder().decode(data));
		object.traverse((o) => {
			if ((o as import('three').Mesh).isMesh) (o as import('three').Mesh).material = material;
		});
	} else {
		throw new Error(`A ${format.toUpperCase()} file can't be shown in 3D.`);
	}
	const holder = new THREE.Group();
	holder.add(object);
	holder.updateMatrixWorld(true);
	const box = new THREE.Box3().setFromObject(holder);
	if (box.isEmpty()) throw new Error('This file has nothing to show.');
	const center = box.getCenter(new THREE.Vector3());
	object.position.x -= center.x;
	object.position.z -= center.z;
	object.position.y -= box.min.y;
	return holder;
}

/** A scene with lights and a camera that frames `object` from above the front. */
async function stage(object: Object3D, aspect: number) {
	const THREE = await loadThree();
	const scene = new THREE.Scene();
	scene.add(new THREE.HemisphereLight(0xffffff, 0x445566, 2.2));
	const sun = new THREE.DirectionalLight(0xffffff, 2.2);
	sun.position.set(1, 2, 1.5);
	scene.add(sun);
	const back = new THREE.DirectionalLight(0xffffff, 0.8);
	back.position.set(-1.5, 0.5, -1);
	scene.add(back);
	scene.add(object);
	const sphere = new THREE.Box3().setFromObject(object).getBoundingSphere(new THREE.Sphere());
	const camera = new THREE.PerspectiveCamera(35, aspect, sphere.radius / 100, sphere.radius * 100);
	frame(THREE, camera, sphere);
	return { THREE, scene, camera, target: sphere.center.clone() };
}

function frame(THREE: Three, camera: PerspectiveCamera, sphere: import('three').Sphere) {
	const fov = (camera.fov * Math.PI) / 180;
	const dist = (sphere.radius / Math.sin(fov / 2)) * 1.05;
	const dir = new THREE.Vector3(1, 0.8, 1.4).normalize();
	camera.position.copy(sphere.center).addScaledVector(dir, dist);
	camera.lookAt(sphere.center);
	camera.updateProjectionMatrix();
}

export interface Viewer {
	/** The current view as a PNG, for the model's picture. */
	snapshot(): Promise<Blob>;
	/** Back to the first view. */
	reset(): void;
	dispose(): void;
}

/** Shows `object` in `canvas`, turned with a finger or the mouse. */
export async function showModel(canvas: HTMLCanvasElement, object: Object3D): Promise<Viewer> {
	const { OrbitControls } = await import('three/examples/jsm/controls/OrbitControls.js');
	const rect = () => canvas.getBoundingClientRect();
	const { THREE, scene, camera, target } = await stage(
		object,
		rect().width / Math.max(1, rect().height)
	);
	const renderer: WebGLRenderer = new THREE.WebGLRenderer({
		canvas,
		antialias: true,
		alpha: true,
		preserveDrawingBuffer: true
	});
	renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
	const controls = new OrbitControls(camera, canvas);
	controls.target.copy(target);
	controls.enableDamping = true;
	controls.update();
	const start = camera.position.clone();

	const resize = () => {
		const { width, height } = rect();
		if (width === 0 || height === 0) return;
		renderer.setSize(width, height, false);
		camera.aspect = width / height;
		camera.updateProjectionMatrix();
		draw();
	};
	// Drawn only when something changes: while it is turned, until the
	// damping settles, and on a resize. A still model costs nothing.
	let running = true;
	let frameId = 0;
	let held = false;
	const step = () => {
		if (!running) return;
		// frameId stays set while updating, so the change event this fires
		// doesn't start a second chain of frames.
		const moving = controls.update();
		renderer.render(scene, camera);
		frameId = moving || held ? requestAnimationFrame(step) : 0;
	};
	const draw = () => {
		if (running && !frameId) frameId = requestAnimationFrame(step);
	};
	controls.addEventListener('start', () => {
		held = true;
		draw();
	});
	controls.addEventListener('end', () => {
		held = false;
		draw();
	});
	controls.addEventListener('change', draw);
	resize();
	const observer = new ResizeObserver(resize);
	observer.observe(canvas);
	draw();

	return {
		snapshot: () => {
			renderer.render(scene, camera);
			return square(canvas);
		},
		reset: () => {
			camera.position.copy(start);
			controls.target.copy(target);
			controls.update();
			draw();
		},
		dispose: () => {
			running = false;
			cancelAnimationFrame(frameId);
			observer.disconnect();
			controls.dispose();
			renderer.dispose();
			disposeObject(object);
		}
	};
}

/** The middle square of the canvas as a 512 px PNG. */
function square(canvas: HTMLCanvasElement): Promise<Blob> {
	const out = document.createElement('canvas');
	out.width = out.height = 512;
	const side = Math.min(canvas.width, canvas.height);
	const ctx = out.getContext('2d');
	if (!ctx) return Promise.reject(new Error('Could not draw the picture.'));
	ctx.drawImage(
		canvas,
		(canvas.width - side) / 2,
		(canvas.height - side) / 2,
		side,
		side,
		0,
		0,
		512,
		512
	);
	return toPng(out);
}

function toPng(canvas: HTMLCanvasElement): Promise<Blob> {
	return new Promise((resolve, reject) =>
		canvas.toBlob(
			(b) => (b ? resolve(b) : reject(new Error('Could not draw the picture.'))),
			'image/png'
		)
	);
}

/** Draws a 512 px picture of a model file, off screen. */
export async function renderThumbnail(url: string, format: string): Promise<Blob> {
	const object = await loadModel(url, format);
	const { THREE, scene, camera } = await stage(object, 1);
	const canvas = document.createElement('canvas');
	canvas.width = canvas.height = 512;
	const renderer = new THREE.WebGLRenderer({
		canvas,
		antialias: true,
		alpha: true,
		preserveDrawingBuffer: true
	});
	try {
		renderer.setSize(512, 512, false);
		renderer.render(scene, camera);
		return await toPng(canvas);
	} finally {
		renderer.dispose();
		renderer.forceContextLoss();
		disposeObject(object);
	}
}

function disposeObject(object: Object3D) {
	object.traverse((o) => {
		const mesh = o as import('three').Mesh;
		if (!mesh.isMesh) return;
		mesh.geometry?.dispose();
		const m = mesh.material;
		for (const x of Array.isArray(m) ? m : [m]) x?.dispose();
	});
}
