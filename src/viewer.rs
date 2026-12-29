use std::f32::consts::PI;
use std::os::raw::c_void;
use std::path::Path;
use std::process;
use std::time::Instant;

use cgmath::{Deg, Point3};
use collision::Aabb;
use gl;
use gltf;
use glutin;
use glutin::event::ElementState::*;
use glutin::event::{Event, KeyboardInput, MouseButton, MouseScrollDelta, VirtualKeyCode, WindowEvent};
use glutin::event_loop::{ControlFlow, EventLoop};
use glutin::platform::run_return::EventLoopExtRunReturn;
use glutin::window::WindowBuilder;
use glutin::{Api, GlProfile, GlRequest, PossiblyCurrent, WindowedContext};

type PhysicalSize = glutin::dpi::PhysicalSize<f64>;

use image::DynamicImage;
use log::{error, info, warn};

use crate::controls::CameraMovement::*;
use crate::controls::{NavState, OrbitControls};
use crate::framebuffer::Framebuffer;
use crate::importdata::ImportData;
use crate::render::math::*;
use crate::render::*;
use crate::utils::{gl_check_error, print_context_info, print_elapsed, FrameTimer};

// TODO!: complete and pass through draw calls? or get rid of multiple shaders?
// How about state ordering anyway?
// struct DrawState {
//     current_shader: ShaderFlags,
//     back_face_culling_enabled: bool
// }

#[derive(Copy, Clone)]
pub struct CameraOptions {
    pub index: i32,
    pub position: Option<Vector3>,
    pub target: Option<Vector3>,
    pub fovy: Deg<f32>,
    pub straight: bool,
}

#[derive(Copy, Clone)]
pub struct AnimationOptions {
    /// Animation index to play. `None` plays every animation, `-1` disables playback.
    pub index: Option<i32>,
    /// Pose used for screenshots, in seconds.
    pub time: f32,
}

pub struct GltfViewer {
    size: PhysicalSize,
    dpi_factor: f64,

    orbit_controls: OrbitControls,
    events_loop: Option<EventLoop<()>>,
    gl_window: Option<WindowedContext<PossiblyCurrent>>,
    // kept alive for the lifetime of the viewer when rendering headless
    _headless_context: Option<glutin::Context<PossiblyCurrent>>,

    // TODO!: get rid of scene?
    root: Root,
    scene: Scene,

    camera_options: CameraOptions,
    animation_indices: Option<Vec<usize>>,
    animation_time: f32,
    animation_playing: bool,

    delta_time: f64, // seconds
    last_frame: Instant,

    render_timer: FrameTimer,
}

/// Note about `headless` and `visible`: True headless rendering doesn't work on
/// all operating systems, but an invisible window usually works
impl GltfViewer {
    pub fn new(
        source: &str,
        width: u32,
        height: u32,
        headless: bool,
        visible: bool,
        camera_options: CameraOptions,
        scene_index: usize,
        animation_options: AnimationOptions,
        screenshot: bool,
    ) -> GltfViewer {
        let gl_request = GlRequest::Specific(Api::OpenGl, (3, 3));
        let gl_profile = GlProfile::Core;
        // glutin >= 0.20 needs an event loop for headless contexts as well
        let events_loop = EventLoop::new();
        let (events_loop, gl_window, headless_context, dpi_factor, inner_size) = if headless {
            let headless_context = glutin::ContextBuilder::new()
                // .with_gl(gl_request)
                // .with_gl_profile(gl_profile)
                .build_headless(&events_loop, glutin::dpi::PhysicalSize::new(width, height))
                .unwrap();
            let headless_context = unsafe { headless_context.make_current().unwrap() };
            gl::load_with(|symbol| headless_context.get_proc_address(symbol) as *const _);
            let framebuffer = Framebuffer::new(width, height);
            framebuffer.bind();
            unsafe {
                gl::Viewport(0, 0, width as i32, height as i32);
            }

            (
                None,
                None,
                Some(headless_context),
                1.0,
                PhysicalSize::new(width as f64, height as f64),
            ) // TODO: real height (retina? (should be the same as PhysicalSize when headless?))
        } else {
            // glutin: initialize and configure
            let window_size = glutin::dpi::LogicalSize::new(width as f64, height as f64);

            // TODO?: hints for 4.1, core profile, forward compat
            let window = WindowBuilder::new()
                .with_title("gltf-viewer")
                .with_inner_size(window_size)
                .with_visible(visible);

            let context = glutin::ContextBuilder::new()
                .with_gl(gl_request)
                .with_gl_profile(gl_profile)
                .with_vsync(true);
            let gl_window = context.build_windowed(window, &events_loop).unwrap();
            let gl_window = unsafe { gl_window.make_current().unwrap() };

            // Real dimensions might be much higher on High-DPI displays
            let dpi_factor = gl_window.window().scale_factor();
            let inner_size: PhysicalSize = gl_window.window().inner_size().cast();

            // gl: load all OpenGL function pointers
            gl::load_with(|symbol| gl_window.get_proc_address(symbol) as *const _);

            (
                Some(events_loop),
                Some(gl_window),
                None,
                dpi_factor,
                inner_size,
            )
        };

        let mut orbit_controls = OrbitControls::new(Point3::new(0.0, 0.0, 2.0), inner_size);
        orbit_controls.camera = Camera::default();
        orbit_controls.camera.fovy = camera_options.fovy;
        orbit_controls
            .camera
            .update_aspect_ratio(inner_size.width as f32 / inner_size.height as f32); // updates projection matrix

        unsafe {
            print_context_info();

            gl::ClearColor(0.0, 1.0, 0.0, 1.0); // green for debugging
            gl::Clear(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT);

            if headless || !visible {
                // transparent background for screenshots
                gl::ClearColor(0.0, 0.0, 0.0, 0.0);
            } else {
                gl::ClearColor(0.1, 0.2, 0.3, 1.0);
            }

            gl::Enable(gl::DEPTH_TEST);

            // TODO: keyboard switch?
            // draw in wireframe
            // gl::PolygonMode(gl::FRONT_AND_BACK, gl::LINE);
        };

        let (root, scene) = Self::load(source, scene_index);
        let animation_indices = resolve_animation_indices(&root, animation_options.index);
        let animation_playing = animation_indices.is_some() && !screenshot;
        let mut viewer = GltfViewer {
            size: inner_size,
            dpi_factor,

            orbit_controls,

            events_loop,
            gl_window,
            _headless_context: headless_context,

            root,
            scene,

            camera_options,
            animation_indices,
            animation_time: animation_options.time.max(0.0),
            animation_playing,

            delta_time: 0.0, // seconds
            last_frame: Instant::now(),

            render_timer: FrameTimer::new("rendering", 300),
        };
        unsafe {
            gl_check_error!();
        };

        viewer.apply_current_pose();

        if camera_options.index != 0 && camera_options.index >= viewer.root.camera_nodes.len() as i32 {
            error!(
                "No camera with index {} found in glTF file (max: {})",
                camera_options.index,
                viewer.root.camera_nodes.len() as i32 - 1
            );
            process::exit(2)
        }
        if !viewer.root.camera_nodes.is_empty() && camera_options.index != -1 {
            {
                let cam_node = viewer.root.get_camera_node(camera_options.index as usize);
                let cam_node_info = format!("{} ({:?})", cam_node.index, cam_node.name);
                let cam = cam_node.camera.as_ref().unwrap();
                info!(
                    "Using camera {} on node {}",
                    cam.description(),
                    cam_node_info
                );
            }
            viewer.apply_gltf_camera();
            if camera_options.position.is_some() || camera_options.target.is_some() {
                warn!("Ignoring --cam-pos / --cam-target since --cam-index is given.")
            }
        } else {
            info!("Determining camera view from bounding box");
            viewer.set_camera_from_bounds(camera_options.straight);

            if let Some(p) = camera_options.position {
                viewer.orbit_controls.position = Point3::from_vec(p)
            }
            if let Some(target) = camera_options.target {
                viewer.orbit_controls.target = Point3::from_vec(target)
            }
        }

        viewer
    }

    pub fn load(source: &str, scene_index: usize) -> (Root, Scene) {
        let mut start_time = Instant::now();
        // TODO!: http source
        // let gltf =
        if source.starts_with("http") {
            panic!("not implemented: HTTP support temporarily removed.")
            // let http_source = HttpSource::new(source);
            // let import = gltf::Import::custom(http_source, Default::default());
            // let gltf = import_gltf(import);
            // println!(); // to end the "progress dots"
            // gltf
        }
        //     else {
        let (doc, buffers, images) = match gltf::import(source) {
            Ok(tuple) => tuple,
            Err(err) => {
                error!("glTF import failed: {:?}", err);
                if let gltf::Error::Io(_) = err {
                    error!("Hint: Are the .bin file(s) referenced by the .gltf file available?")
                }
                process::exit(1)
            }
        };
        let imp = ImportData {
            doc,
            buffers,
            images,
        };

        print_elapsed("Imported glTF in ", start_time);
        start_time = Instant::now();

        // load first scene
        if scene_index >= imp.doc.scenes().len() {
            error!(
                "Scene index too high - file has only {} scene(s)",
                imp.doc.scenes().len()
            );
            process::exit(3)
        }
        let base_path = Path::new(source);
        let mut root = Root::from_gltf(&imp, base_path);
        let scene = Scene::from_gltf(&imp.doc.scenes().nth(scene_index).unwrap(), &mut root);
        print_elapsed(
            &format!(
                "Loaded scene with {} nodes, {} meshes in ",
                imp.doc.nodes().count(),
                imp.doc.meshes().len()
            ),
            start_time,
        );

        (root, scene)
    }

    /// determine "nice" camera perspective from bounding box. Inspired by donmccurdy/three-gltf-viewer
    fn set_camera_from_bounds(&mut self, straight: bool) {
        let bounds = &self.scene.bounds;
        let size = (bounds.max - bounds.min).magnitude();
        let center = bounds.center();

        // TODO: x,y addition optional
        let cam_pos = if straight {
            Point3::new(center.x, center.y, center.z + size * 0.75)
        } else {
            Point3::new(
                center.x + size / 2.0,
                center.y + size / 5.0,
                center.z + size / 2.0,
            )
        };

        self.orbit_controls.position = cam_pos;
        self.orbit_controls.target = center;
        self.orbit_controls.camera.znear = size / 100.0;
        self.orbit_controls.camera.zfar = Some(size * 20.0);
        self.orbit_controls.camera.update_projection_matrix();
    }

    pub fn start_render_loop(&mut self) {
        loop {
            // per-frame time logic
            // NOTE: Deliberately ignoring the seconds of `elapsed()`
            self.delta_time = self.last_frame.elapsed().as_secs_f64();
            self.last_frame = Instant::now();

            // events
            let mut toggle_animation = false;
            let mut cycle_animation = false;
            let keep_running = process_events(
                &mut self.events_loop.as_mut().unwrap(),
                self.gl_window.as_mut().unwrap(),
                &mut self.orbit_controls,
                &mut self.dpi_factor,
                &mut self.size,
                &mut toggle_animation,
                &mut cycle_animation,
            );
            if toggle_animation {
                self.toggle_animation_playback();
            }
            if cycle_animation {
                self.cycle_animation();
            }
            if !keep_running {
                unsafe {
                    gl_check_error!();
                } // final error check so errors don't go unnoticed
                break;
            }

            self.orbit_controls.frame_update(self.delta_time); // keyboard navigation

            if self.animation_playing {
                let duration = self
                    .root
                    .animation_duration(self.animation_indices.as_deref());
                self.animation_time += self.delta_time as f32;
                if duration > 0.0 {
                    self.animation_time %= duration;
                }
            }

            self.draw();

            self.gl_window.as_ref().unwrap().swap_buffers().unwrap();
        }
    }

    // Returns whether to keep running
    pub fn draw(&mut self) {
        // render
        unsafe {
            self.render_timer.start();

            gl::Clear(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT);

            self.apply_current_pose();
            if self.uses_gltf_camera() {
                self.apply_gltf_camera();
            }

            let cam_params = self.orbit_controls.camera_params();
            self.scene.draw(&mut self.root, &cam_params);

            self.render_timer.end();
        }
    }

    pub fn screenshot(&mut self, filename: &str) {
        self.draw();

        let mut img = DynamicImage::new_rgba8(self.size.width as u32, self.size.height as u32);
        unsafe {
            let pixels = img.as_mut_rgba8().unwrap();
            gl::PixelStorei(gl::PACK_ALIGNMENT, 1);
            gl::ReadPixels(
                0,
                0,
                self.size.width as i32,
                self.size.height as i32,
                gl::RGBA,
                gl::UNSIGNED_BYTE,
                pixels.as_mut_ptr() as *mut c_void,
            );
            gl_check_error!();
        }

        let img = img.flipv();
        if let Err(err) = img.save(filename) {
            error!("{}", err);
        } else {
            println!(
                "Saved {}x{} screenshot to {}",
                self.size.width, self.size.height, filename
            );
        }
    }
    pub fn multiscreenshot(&mut self, filename: &str, count: u32) {
        let min_angle: f32 = 0.0;
        let max_angle: f32 = 2.0 * PI;
        let increment_angle: f32 = ((max_angle - min_angle) / (count as f32)) as f32;
        let suffix_length = count.to_string().len();
        for i in 1..=count {
            self.orbit_controls.rotate_object(increment_angle);
            let dot = filename.rfind('.').unwrap_or_else(|| filename.len());
            let mut actual_name = filename.to_string();
            actual_name.insert_str(
                dot,
                &format!("_{:0suffix_length$}", i, suffix_length = suffix_length),
            );
            self.screenshot(&actual_name[..]);
        }
    }

    fn uses_gltf_camera(&self) -> bool {
        !self.root.camera_nodes.is_empty() && self.camera_options.index != -1
    }

    fn apply_gltf_camera(&mut self) {
        let cam_node = self
            .root
            .get_camera_node(self.camera_options.index as usize);
        let cam_node_info = format!("{} ({:?})", cam_node.index, cam_node.name);
        let cam = cam_node.camera.as_ref().unwrap().clone();
        let transform = cam_node.final_transform;
        let _ = cam_node_info;
        self.orbit_controls.set_camera(&cam, &transform);
    }

    fn apply_current_pose(&mut self) {
        self.root
            .apply_animations(self.animation_indices.as_deref(), self.animation_time);
        self.scene.update_transforms(&mut self.root);
    }

    fn toggle_animation_playback(&mut self) {
        if self.animation_indices.is_some() {
            self.animation_playing = !self.animation_playing;
            info!(
                "Animation {}",
                if self.animation_playing {
                    "playing"
                } else {
                    "paused"
                }
            );
        }
    }

    fn cycle_animation(&mut self) {
        if self.root.animations.is_empty() {
            return;
        }
        let next = match self.animation_indices.as_deref() {
            Some([index]) => (index + 1) % self.root.animations.len(),
            _ => 0,
        };
        self.animation_indices = Some(vec![next]);
        self.animation_time = 0.0;
        self.animation_playing = true;
        let name = self.root.animations[next]
            .name
            .clone()
            .unwrap_or_else(|| format!("animation {}", next));
        info!("Playing {}", name);
    }
}

fn resolve_animation_indices(root: &Root, requested: Option<i32>) -> Option<Vec<usize>> {
    if root.animations.is_empty() {
        return None;
    }
    match requested {
        None => Some((0..root.animations.len()).collect()),
        Some(index) if index < 0 => None,
        Some(index) => {
            let index = index as usize;
            if index >= root.animations.len() {
                error!(
                    "No animation with index {} found in glTF file (max: {})",
                    index,
                    root.animations.len() - 1
                );
                process::exit(4)
            }
            Some(vec![index])
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn process_events(
    events_loop: &mut EventLoop<()>,
    gl_window: &WindowedContext<PossiblyCurrent>,
    mut orbit_controls: &mut OrbitControls,
    dpi_factor: &mut f64,
    size: &mut PhysicalSize,
    toggle_animation: &mut bool,
    cycle_animation: &mut bool,
) -> bool {
    let mut keep_running = true;
    #[allow(clippy::single_match)]
    // process all pending events, then return to the render loop
    events_loop.run_return(|event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        match event {
            Event::MainEventsCleared => *control_flow = ControlFlow::Exit,
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    keep_running = false;
                }
                WindowEvent::Destroyed => {
                    // Log and exit?
                    panic!("WindowEvent::Destroyed, unimplemented.");
                }
                WindowEvent::Resized(physical) => {
                    gl_window.resize(physical);
                    let ph: PhysicalSize = physical.cast();

                    // This doesn't seem to be needed on macOS but linux X11, Wayland and Windows
                    // do need it.
                    unsafe {
                        gl::Viewport(0, 0, ph.width as i32, ph.height as i32);
                    }

                    *size = ph;
                    orbit_controls
                        .camera
                        .update_aspect_ratio((ph.width / ph.height) as f32);
                    orbit_controls.screen_size = ph;
                }
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    *dpi_factor = scale_factor;
                }
                WindowEvent::DroppedFile(_path_buf) => {
                    // TODO: drag file in
                }
                WindowEvent::MouseInput {
                    button,
                    state: Pressed,
                    ..
                } => match button {
                    MouseButton::Left => {
                        orbit_controls.state = NavState::Rotating;
                    }
                    MouseButton::Right => {
                        orbit_controls.state = NavState::Panning;
                    }
                    _ => (),
                },
                WindowEvent::MouseInput {
                    button,
                    state: Released,
                    ..
                } => match (button, orbit_controls.state.clone()) {
                    (MouseButton::Left, NavState::Rotating) | (MouseButton::Right, NavState::Panning) => {
                        orbit_controls.state = NavState::None;
                        orbit_controls.handle_mouse_up();
                    }
                    _ => (),
                },
                WindowEvent::CursorMoved { position, .. } => orbit_controls.handle_mouse_move(position),
                WindowEvent::MouseWheel {
                    delta: MouseScrollDelta::PixelDelta(ph),
                    ..
                } => {
                    orbit_controls.process_mouse_scroll(ph.y as f32);
                }
                WindowEvent::MouseWheel {
                    delta: MouseScrollDelta::LineDelta(_rows, lines),
                    ..
                } => {
                    orbit_controls.process_mouse_scroll(lines * 3.0);
                }
                WindowEvent::KeyboardInput { input, .. } => {
                    keep_running = process_input(
                        input,
                        &mut orbit_controls,
                        toggle_animation,
                        cycle_animation,
                    );
                }
                _ => (),
            },
            _ => (),
        }
    });

    keep_running
}

fn process_input(
    input: KeyboardInput,
    controls: &mut OrbitControls,
    toggle_animation: &mut bool,
    cycle_animation: &mut bool,
) -> bool {
    let pressed = match input.state {
        Pressed => true,
        Released => false,
    };
    if let Some(code) = input.virtual_keycode {
        match code {
            VirtualKeyCode::Escape if pressed => return false,
            VirtualKeyCode::Space if pressed => *toggle_animation = true,
            VirtualKeyCode::N if pressed => *cycle_animation = true,
            VirtualKeyCode::W | VirtualKeyCode::Up => controls.process_keyboard(FORWARD, pressed),
            VirtualKeyCode::S | VirtualKeyCode::Down => controls.process_keyboard(BACKWARD, pressed),
            VirtualKeyCode::A | VirtualKeyCode::Left => controls.process_keyboard(LEFT, pressed),
            VirtualKeyCode::D | VirtualKeyCode::Right => controls.process_keyboard(RIGHT, pressed),
            _ => (),
        }
    }
    true
}
