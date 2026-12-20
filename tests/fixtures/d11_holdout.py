"""New families frozen after H01/H02 moved into candidate regression."""

from tests.d01_samples import sample


SAMPLES = {
    "H03": sample({
        "Work/Operator.sln": "Microsoft Visual Studio Solution File, Format Version 12.00",
        "Work/Service/Service.csproj": '<Project Sdk="Microsoft.NET.Sdk.Web"></Project>',
        "Work/Service/Program.cs": "var app = WebApplication.Create().Build();",
        "Work/Tool/Tool.csproj": '<Project Sdk="Microsoft.NET.Sdk"></Project>',
        "Work/Tool/Program.cs": 'System.Console.WriteLine("check");',
        "Work/Service/obj/Generated.cs": "// generated",
    }, groups=(("Work", "project", None), ("Work/Service", "project", "Work"),
               ("Work/Tool", "project", "Work")), excluded=("Work/Service/obj",)),
    "H04": sample({
        "Kit/go.mod": "module example.invalid/kit\n\ngo 1.23",
        "Kit/cmd/kit/main.go": "package main\nfunc main() {}",
        "Kit/helpers/go.mod": "module example.invalid/helpers\n\ngo 1.23",
        "Kit/helpers/main.go": "package main\nfunc main() {}",
        "Kit/helpers/README.md": "Independently usable from the command line.",
        "Kit/vendor/thirdparty/util.go": "package thirdparty",
    }, groups=(("Kit", "project", None), ("Kit/helpers", "project", "Kit")),
        excluded=("Kit/vendor",)),
}
