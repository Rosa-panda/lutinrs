// Host-only fallback when java's compiler module exists but a javac executable
// is not installed. Arguments are the compiler arguments, not executable code.
public final class CompileFixture {
    public static void main(String[] args) {
        var compiler = javax.tools.ToolProvider.getSystemJavaCompiler();
        if (compiler == null) throw new IllegalStateException("JDK compiler unavailable");
        System.exit(compiler.run(null, null, null, args));
    }
}
