# Developer conveniences. All game starts go through the runtime.
task :default => :build
task :build do
  sh "cargo", "build", "--manifest-path", "runtime/Cargo.toml", "--locked", "--bins"
  sh "java/gradlew", "-p", "java", "shadowJar"
end

task :run => :build do
  sh "runtime/target/debug/szb-launch", "run", "java/build/jdk25/libs/ZombieBuddy.jar"
end

task :test do
  sh "scripts/compat-check.sh"
end
